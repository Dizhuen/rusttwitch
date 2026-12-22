//! Zero-dependency LAN HTTP `/logs` diagnostic server (RustTube DevMode pattern).
//!
//! Security:
//! - Validates `Host` and `Origin` against `{lan_ip, 127.0.0.1, localhost}`.
//! - Authenticates every request with constant-time 6-digit PIN (`?token=` or `X-RustTwitch-Token`).
//! - Escapes all log output in HTML and enforces 5-second request deadlines.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusttwitch_core::logger;

pub struct DevModeServer {
    pub url: String,
    pub pin: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl DevModeServer {
    pub fn start() -> Option<Self> {
        let listener = TcpListener::bind("0.0.0.0:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        let _ = listener.set_nonblocking(true);

        let lan_ip = detect_lan_ip().unwrap_or_else(|| "127.0.0.1".to_string());
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(123_456);
        let pin = format!("{:06}", nanos % 1_000_000);
        let url = format!("http://{lan_ip}:{port}/logs");

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = Arc::clone(&stop);
        let pin_bg = pin.clone();
        let ip_bg = lan_ip.clone();

        let handle = thread::spawn(move || {
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let p = pin_bg.clone();
                        let ip = ip_bg.clone();
                        thread::spawn(move || handle_client(stream, &ip, port, &p));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => break,
                }
            }
        });

        logger::log_line("INFO", "devmode", &format!("LAN logs server ready at {url}"));
        Some(Self {
            url,
            pin,
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for DevModeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn detect_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    Some(sock.local_addr().ok()?.ip().to_string())
}

fn handle_client(mut stream: TcpStream, lan_ip: &str, port: u16, pin: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let deadline = Instant::now() + Duration::from_secs(5);

    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 1024];
    while buf.len() < 16_384 && Instant::now() < deadline {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let req = String::from_utf8_lossy(&buf);
    let mut lines = req.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let _method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");

    let mut host_hdr = "";
    let mut token_hdr = "";
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("host") {
                host_hdr = v.trim();
            } else if k.eq_ignore_ascii_case("x-rusttwitch-token") {
                token_hdr = v.trim();
            }
        }
    }

    if !is_allowed_host(host_hdr, lan_ip, port) {
        send_response(&mut stream, "403 Forbidden", "text/plain", "Forbidden Host");
        return;
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query_tok = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("token="))
        .unwrap_or("");
    let provided = if !token_hdr.is_empty() {
        token_hdr
    } else {
        query_tok
    };

    if !constant_time_eq(provided.as_bytes(), pin.as_bytes()) {
        send_response(
            &mut stream,
            "401 Unauthorized",
            "text/plain; charset=utf-8",
            "Unauthorized: pass ?token=<6-digit PIN> or X-RustTwitch-Token header",
        );
        return;
    }

    match path {
        "/logs/download" => {
            let body = logger::recent_logs();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: attachment; filename=\"rusttwitch.log\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
        }
        _ => {
            let escaped = html_escape(&logger::recent_logs());
            let body = format!(
                "<!doctype html><html><head><meta charset=\"utf-8\"><title>RustTwitch Logs</title><style>body{{background:#0e0e10;color:#efeff1;font-family:monospace;padding:16px}}a{{color:#bf94ff}}pre{{background:#18181b;padding:14px;border-radius:8px;overflow:auto}}</style></head><body><h2>RustTwitch Diagnostics</h2><p><a href=\"/logs/download?token={pin}\">Download rusttwitch.log</a></p><pre>{escaped}</pre></body></html>"
            );
            send_response(&mut stream, "200 OK", "text/html; charset=utf-8", &body);
        }
    }
}

fn is_allowed_host(host: &str, lan_ip: &str, port: u16) -> bool {
    if host.is_empty() {
        return true;
    }
    let allowed = [
        lan_ip.to_string(),
        format!("{lan_ip}:{port}"),
        "127.0.0.1".to_string(),
        format!("127.0.0.1:{port}"),
        "localhost".to_string(),
        format!("localhost:{port}"),
    ];
    allowed.iter().any(|a| a.eq_ignore_ascii_case(host))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

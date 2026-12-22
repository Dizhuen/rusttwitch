//! Local LAN HTTP diagnostic, log viewer, and web remote server ported from RustTube.
//!
//! Serves:
//! - `GET /` — diagnostic & web remote dashboard (LAN-accessible)
//! - `GET /logs` — live rotating in-memory log viewer (auto-refresh button + download)
//! - `GET /logs/download` — downloads `rusttwitch.log` as `text/plain`
//! - `POST /remote/cmd`, `POST /remote/channel`, `POST /save` — PIN-protected actions

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum RemoteCommand {
    OpenChannel(String),
    PlayPause,
    Back,
    DevModeUrl(String),
}

pub fn detect_lan_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0")
        && sock.connect("8.8.8.8:80").is_ok()
        && let Ok(addr) = sock.local_addr()
    {
        return addr.ip().to_string();
    }
    "127.0.0.1".to_string()
}

pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let h1 = (bytes[i + 1] as char).to_digit(16);
                let h2 = (bytes[i + 2] as char).to_digit(16);
                if let (Some(a), Some(b)) = (h1, h2) {
                    out.push(((a << 4) | b) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn normalize_devmode_url(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.contains('@') {
            return None;
        }
        let host = authority.split(':').next().unwrap_or("");
        if !host.eq_ignore_ascii_case("developer.lge.com") {
            return None;
        }
        let after_host = &rest[authority.len()..];
        let (path_part, query_part) = after_host.split_once('?')?;
        if path_part != "/secure/ResetDevModeSession.dev" {
            return None;
        }
        for pair in query_part.split('&') {
            if let Some(token_part) = pair.strip_prefix("sessionToken=") {
                let tok = token_part.split('#').next().unwrap_or("");
                if !tok.is_empty()
                    && tok
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                {
                    return Some(format!(
                        "https://developer.lge.com/secure/ResetDevModeSession.dev?sessionToken={tok}"
                    ));
                }
            }
        }
        return None;
    }
    if s.starts_with("http://") {
        return None;
    }
    if s.len() >= 32 && s.len() <= 128 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!(
            "https://developer.lge.com/secure/ResetDevModeSession.dev?sessionToken={s}"
        ));
    }
    None
}

fn generate_session_pin() -> String {
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let mut bytes = [0u8; 4];
        if f.read_exact(&mut bytes).is_ok() {
            let val = u32::from_le_bytes(bytes) % 1_000_000;
            return format!("{val:06}");
        }
    }
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    std::process::id().hash(&mut h);
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        d.as_nanos().hash(&mut h);
    }
    let val = h.finish() % 1_000_000;
    format!("{val:06}")
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..ab.len() {
        diff |= ab[i] ^ bb[i];
    }
    diff == 0
}

pub struct LocalPairingServer {
    pub local_url: String,
    pub logs_url: String,
    #[allow(dead_code)]
    pub session_pin: String,
    #[allow(dead_code)]
    pub port: u16,
    stop_flag: Arc<AtomicBool>,
}

impl LocalPairingServer {
    pub fn start_with_remote<F>(on_cmd: F) -> std::io::Result<Self>
    where
        F: Fn(RemoteCommand) + Send + 'static,
    {
        let listener = TcpListener::bind("0.0.0.0:8765")
            .or_else(|_| TcpListener::bind("0.0.0.0:8766"))
            .or_else(|_| TcpListener::bind("0.0.0.0:0"))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let lan_ip = detect_lan_ip();
        let session_pin = generate_session_pin();
        let local_url = format!("http://{lan_ip}:{port}/?token={session_pin}");
        let logs_url = format!("http://{lan_ip}:{port}/logs");
        let stop_flag = Arc::new(AtomicBool::new(false));
        let flag_bg = stop_flag.clone();
        let pin_bg = session_pin.clone();
        let lan_bg = lan_ip.clone();

        std::thread::spawn(move || {
            let mut failed_auths: u32 = 0;
            let mut lockout_until: Option<std::time::Instant> = None;
            while !flag_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        handle_client(
                            &mut stream,
                            &on_cmd,
                            &pin_bg,
                            &lan_bg,
                            port,
                            &mut failed_auths,
                            &mut lockout_until,
                        );
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
            }
        });

        Ok(Self {
            local_url,
            logs_url,
            session_pin,
            port,
            stop_flag,
        })
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

impl Drop for LocalPairingServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn parse_form_field(body: &str, key: &str) -> String {
    for pair in body.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return url_decode(v);
        }
    }
    String::new()
}

fn is_allowed_host(host: &str, lan_ip: &str, port: u16) -> bool {
    let h = host.trim();
    if h.is_empty() {
        return false;
    }
    let allowed = [
        format!("{lan_ip}:{port}"),
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        lan_ip.to_string(),
        "127.0.0.1".to_string(),
        "localhost".to_string(),
    ];
    allowed.iter().any(|a| h.eq_ignore_ascii_case(a))
}

fn is_allowed_origin(origin: &str, lan_ip: &str, port: u16) -> bool {
    let o = origin.trim();
    if o.is_empty() {
        return true;
    }
    let Some(rest) = o.strip_prefix("http://") else {
        return false;
    };
    is_allowed_host(rest.trim_end_matches('/'), lan_ip, port)
}

fn handle_client<F>(
    stream: &mut TcpStream,
    on_cmd: &F,
    session_pin: &str,
    lan_ip: &str,
    port: u16,
    failed_auths: &mut u32,
    lockout_until: &mut Option<std::time::Instant>,
) where
    F: Fn(RemoteCommand) + Send + 'static,
{
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let _ = stream.set_nonblocking(false);

    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut chunk = [0u8; 1024];
    let mut header_end: Option<usize> = None;

    while buf.len() < 16384 {
        let now = std::time::Instant::now();
        if now >= deadline {
            return;
        }
        let _ = stream.set_read_timeout(Some(deadline.saturating_duration_since(now)));
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_header_end(&buf) {
                    header_end = Some(pos);
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let Some(h_end) = header_end else {
        return;
    };

    let headers_str = String::from_utf8_lossy(&buf[..h_end]).into_owned();
    let mut lines = headers_str.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    let (path, query_str) = match raw_path.find('?') {
        Some(q) => (&raw_path[..q], &raw_path[q + 1..]),
        None => (raw_path, ""),
    };

    let mut content_length: usize = 0;
    let mut host_hdr = String::new();
    let mut origin_hdr = String::new();
    let mut token_hdr = String::new();
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            let name = name.trim();
            let val = val.trim();
            if name.eq_ignore_ascii_case("Content-Length") {
                if let Ok(len) = val.parse::<usize>() {
                    content_length = len.min(8192);
                }
            } else if name.eq_ignore_ascii_case("Host") {
                host_hdr = val.to_string();
            } else if name.eq_ignore_ascii_case("Origin") {
                origin_hdr = val.to_string();
            } else if name.eq_ignore_ascii_case("X-RustTwitch-Token") {
                token_hdr = val.to_string();
            }
        }
    }

    if !is_allowed_host(&host_hdr, lan_ip, port) || !is_allowed_origin(&origin_hdr, lan_ip, port) {
        send_http_response(stream, "403 Forbidden", "<h1>403 Forbidden</h1>");
        return;
    }

    let body_start = h_end + 4;
    while buf.len() < body_start + content_length {
        let now = std::time::Instant::now();
        if now >= deadline {
            return;
        }
        let _ = stream.set_read_timeout(Some(deadline.saturating_duration_since(now)));
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.len() >= body_start + content_length {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let body_end = (body_start + content_length).min(buf.len());
    let body = String::from_utf8_lossy(&buf[body_start..body_end]);

    let query_tok = parse_form_field(query_str, "token");
    let body_tok = parse_form_field(&body, "token");
    let authed = constant_time_eq(&query_tok, session_pin)
        || constant_time_eq(&token_hdr, session_pin)
        || constant_time_eq(&body_tok, session_pin);
    let authed_token = if authed { Some(session_pin) } else { None };

    // Read-only LAN diagnostic endpoints are accessible directly without ever leaking `session_pin`
    if method == "GET" && path == "/logs" {
        let html = logs_viewer_html(authed_token);
        send_http_response(stream, "200 OK", &html);
        return;
    }
    if method == "GET" && path == "/logs/download" {
        let text = twitch_core::logger::recent_logs();
        send_plain_download(stream, &text);
        return;
    }
    if method == "GET" && path == "/" {
        let html = web_remote_html(authed_token);
        send_http_response(stream, "200 OK", &html);
        return;
    }

    if let Some(until) = *lockout_until
        && std::time::Instant::now() < until
    {
        send_http_response(
            stream,
            "429 Too Many Requests",
            "<h1>429 Too Many Requests</h1><p>Повторите через несколько секунд.</p>",
        );
        return;
    }

    if !authed {
        *failed_auths = failed_auths.saturating_add(1);
        if *failed_auths >= 5 {
            *lockout_until = Some(std::time::Instant::now() + Duration::from_secs(5));
            *failed_auths = 0;
        }
        send_http_response(stream, "401 Unauthorized", unauthorized_html());
        return;
    }
    *failed_auths = 0;
    *lockout_until = None;

    if method == "POST" && path == "/remote/channel" {
        let ch = parse_form_field(&body, "channel");
        if !ch.trim().is_empty() {
            on_cmd(RemoteCommand::OpenChannel(ch.trim().to_string()));
        }
        send_redirect_home(stream, session_pin);
    } else if method == "POST" && path == "/remote/cmd" {
        let act = parse_form_field(&body, "action");
        match act.as_str() {
            "play_pause" => on_cmd(RemoteCommand::PlayPause),
            "back" => on_cmd(RemoteCommand::Back),
            _ => {}
        }
        send_redirect_home(stream, session_pin);
    } else if method == "POST" && path == "/save" {
        let raw_url = parse_form_field(&body, "url");
        if let Some(clean_url) = normalize_devmode_url(&raw_url) {
            on_cmd(RemoteCommand::DevModeUrl(clean_url));
            send_http_response(stream, "200 OK", pairing_success_html());
        } else {
            send_http_response(stream, "400 Bad Request", pairing_error_html());
        }
    } else {
        send_http_response(stream, "404 Not Found", "<h1>404</h1>");
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    if buf.len() < 4 {
        return None;
    }
    let mut i = 0;
    while i + 3 < buf.len() {
        if buf[i] == b'\r' && buf[i + 1] == b'\n' && buf[i + 2] == b'\r' && buf[i + 3] == b'\n' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn send_redirect_home(stream: &mut TcpStream, token: &str) {
    let resp = format!(
        "HTTP/1.1 303 See Other\r\nLocation: /?token={token}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn unauthorized_html() -> &'static str {
    r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>RustTwitch — Вход</title><style>body{background:#0e0e10;color:#efeff1;font-family:sans-serif;display:flex;justify-content:center;padding:32px}.card{max-width:360px;width:100%;background:#18181b;border-radius:14px;padding:20px}input,button{width:100%;box-sizing:border-box;padding:12px;border-radius:8px;margin-top:8px;font-size:15px}input{background:#0e0e10;color:#fff;border:1px solid #38383f}button{background:#9146ff;color:#fff;border:0;font-weight:bold}</style></head><body><div class="card"><h1>Введите 6-значный PIN</h1><form method="GET" action="/"><input type="text" name="token" placeholder="6-значный PIN" required><button type="submit">Войти</button></form></div></body></html>"#
}

fn send_plain_download(stream: &mut TcpStream, body: &str) {
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Disposition: attachment; filename=\"rusttwitch.log\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn logs_viewer_html(authed_token: Option<&str>) -> String {
    let raw = twitch_core::logger::recent_logs();
    let count = raw.lines().count();
    let path_str = twitch_core::logger::current_log_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(in-memory)".into());
    let body = html_escape(&raw);
    let q = match authed_token {
        Some(tok) => format!("?token={}", html_escape(tok)),
        None => String::new(),
    };
    let path = html_escape(&path_str);
    format!(
        r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>RustTwitch — Журнал событий</title><style>body{{background:#0e0e10;color:#efeff1;font-family:monospace;margin:0;padding:16px}}.bar{{display:flex;gap:10px;align-items:center;margin-bottom:12px;flex-wrap:wrap;font-family:sans-serif}}a.btn{{background:#26262c;color:#efeff1;text-decoration:none;padding:8px 14px;border-radius:8px;font-weight:700}}a.btn.accent{{background:#9146ff}}pre{{background:#18181b;border:1px solid #2f2f35;border-radius:10px;padding:12px;overflow:auto;max-height:80vh;font-size:12px;line-height:1.45;white-space:pre-wrap;word-break:break-word}}</style></head><body><div class="bar"><a class="btn" href="/{q}">← Пульт</a><a class="btn accent" href="/logs{q}">Обновить ({count})</a><a class="btn" href="/logs/download{q}">Скачать .log</a><span style="color:#adadb8;font-size:12px">{path}</span></div><pre>{body}</pre></body></html>"#
    )
}

fn send_http_response(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len(),
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn web_remote_html(authed_token: Option<&str>) -> String {
    let ver = option_env!("RUSTTWITCH_APP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let logs_href = match authed_token {
        Some(tok) => format!("/logs?token={}", html_escape(tok)),
        None => "/logs".to_string(),
    };
    let token_input = match authed_token {
        Some(tok) => format!(
            r#"<input type="hidden" name="token" value="{}">"#,
            html_escape(tok)
        ),
        None => {
            r#"<input type="text" name="token" placeholder="6-значный PIN с экрана ТВ" required>"#
                .to_string()
        }
    };
    let tmpl = r#"<!DOCTYPE html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>RustTwitch — Веб-пульт и диагностика</title>
<style>
body{background:#0e0e10;color:#efeff1;font-family:sans-serif;margin:0;padding:18px;display:flex;flex-direction:column;align-items:center;gap:16px}
.card{max-width:460px;width:100%;background:#18181b;border-radius:14px;padding:18px;box-sizing:border-box}
h1{font-size:19px;margin:0 0 10px}
p{font-size:13px;color:#adadb8;line-height:1.45;margin:6px 0}
input{width:100%;box-sizing:border-box;padding:12px;border-radius:8px;border:1px solid #38383f;background:#0e0e10;color:#fff;font-size:15px;margin:8px 0}
button{width:100%;padding:12px;border:0;border-radius:8px;background:#9146ff;color:#fff;font-size:15px;font-weight:bold;cursor:pointer;margin-top:6px}
button.sec{background:#26262c;color:#efeff1}
</style>
</head>
<body>
<div class="card">
<h1>RustTwitch v__VERSION__ — Диагностика</h1>
<p>Журнал событий приложения на ТВ в реальном времени.</p>
<a href="__LOGS_HREF__" style="display:block;text-align:center;background:#9146ff;color:#fff;text-decoration:none;padding:11px;border-radius:10px;font-weight:700">Открыть журнал событий (/logs)</a>
</div>
<div class="card">
<h1>Открыть канал Twitch</h1>
<form method="POST" action="/remote/channel">__TOKEN_INPUT__
<input type="text" name="channel" placeholder="Логин канала Twitch..." required>
<button type="submit">Открыть на ТВ</button>
</form>
</div>
<div class="card">
<h1>Продление LG DevMode</h1>
<p>Вставьте ссылку <code>ResetDevModeSession</code> из письма LG или <code>sessionToken</code>.</p>
<form method="POST" action="/save">__TOKEN_INPUT__
<input type="text" name="url" placeholder="Ссылка ResetDevModeSession или sessionToken" required>
<button type="submit" class="sec">Сохранить</button>
</form>
</div>
</body>
</html>"#;
    tmpl.replace("__LOGS_HREF__", &logs_href)
        .replace("__TOKEN_INPUT__", &token_input)
        .replace("__VERSION__", ver)
}

fn pairing_success_html() -> &'static str {
    r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8"><title>RustTwitch — Готово</title><style>body{background:#0e0e10;color:#efeff1;font-family:sans-serif;padding:24px}</style></head><body><h1>Ссылка сохранена</h1><p><a style="color:#bf94ff" href="/">Вернуться</a></p></body></html>"#
}

fn pairing_error_html() -> &'static str {
    r#"<!DOCTYPE html><html lang="ru"><head><meta charset="utf-8"><title>RustTwitch — Ошибка</title><style>body{background:#0e0e10;color:#efeff1;font-family:sans-serif;padding:24px}</style></head><body><h1>Некорректная ссылка</h1><p>Ожидается ссылка <code>ResetDevModeSession.dev?sessionToken=...</code> или hex-токен (32–128 символов).</p><p><a style="color:#bf94ff" href="/">Попробовать снова</a></p></body></html>"#
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_decode_handles_utf8_and_plus() {
        assert_eq!(url_decode("hello+world"), "hello world");
        assert_eq!(url_decode("%D0%9F%D1%80%D0%B8%D0%B2%D0%B5%D1%82"), "Привет");
    }

    #[test]
    fn normalize_devmode_url_strict_https_and_host() {
        assert!(
            normalize_devmode_url(
                "http://developer.lge.com/secure/ResetDevModeSession.dev?sessionToken=abc"
            )
            .is_none()
        );
        assert!(
            normalize_devmode_url(
                "https://evil.com/secure/ResetDevModeSession.dev?sessionToken=abc"
            )
            .is_none()
        );
        assert_eq!(
            normalize_devmode_url(
                "https://developer.lge.com/secure/ResetDevModeSession.dev?sessionToken=abc123"
            )
            .as_deref(),
            Some("https://developer.lge.com/secure/ResetDevModeSession.dev?sessionToken=abc123")
        );
    }

    #[test]
    fn host_and_origin_validation() {
        assert!(is_allowed_host("192.168.1.50:8765", "192.168.1.50", 8765));
        assert!(!is_allowed_host("evil.example:8765", "192.168.1.50", 8765));
        assert!(is_allowed_origin(
            "http://192.168.1.50:8765",
            "192.168.1.50",
            8765
        ));
        assert!(!is_allowed_origin(
            "https://evil.example",
            "192.168.1.50",
            8765
        ));
    }

    #[test]
    fn unauthenticated_html_never_leaks_session_pin() {
        let pin = "424242";
        let unauth_home = web_remote_html(None);
        assert!(!unauth_home.contains(pin));
        assert!(unauth_home.contains(r#"placeholder="6-значный PIN"#));

        let unauth_logs = logs_viewer_html(None);
        assert!(!unauth_logs.contains(pin));

        let auth_home = web_remote_html(Some(pin));
        assert!(auth_home.contains(r#"value="424242""#));
    }
}

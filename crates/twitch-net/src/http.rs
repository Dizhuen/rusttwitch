//! Lightweight HTTPS/1.1 client built directly on `std::net::TcpStream` + `rustls` (`webpki-roots`).
//!
//! Zero external HTTP crate bloat (keeps the LG webOS 3.5 ARMv7 binary tiny and strictly `glibc <= 2.12`).

use crate::build_tls_client_config;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(12);
pub const DEFAULT_USER_AGENT: &str = "RustTwitch/0.3 (LG webOS 3.5; ARMv7)";

#[derive(Debug, Error)]
pub enum HttpError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("DNS/TCP connect failed for {host}: {source}")]
    Connect {
        host: String,
        #[source]
        source: std::io::Error,
    },
    #[error("TLS error: {0}")]
    Tls(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("HTTP protocol error: {0}")]
    Protocol(String),
    #[error("too many redirects")]
    TooManyRedirects,
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedUrl {
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
}

pub fn parse_https_url(url: &str) -> Result<ParsedUrl, HttpError> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| HttpError::InvalidUrl(format!("only https:// is supported: {url}")))?;
    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(HttpError::InvalidUrl("empty host".into()));
    }
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if !h.contains(']') && p.chars().all(|c| c.is_ascii_digit()) {
            let port_num = p
                .parse::<u16>()
                .map_err(|_| HttpError::InvalidUrl(format!("invalid port: {p}")))?;
            (h.to_owned(), port_num)
        } else {
            (authority.to_owned(), 443)
        }
    } else {
        (authority.to_owned(), 443)
    };
    Ok(ParsedUrl {
        host,
        port,
        path_and_query: path_and_query.to_owned(),
    })
}

/// RFC 3986 percent-encoding (preserves unreserved `A-Z a-z 0-9 - _ . ~`).
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Clone)]
pub struct HttpsClient {
    tls_config: Arc<ClientConfig>,
    timeout: Duration,
}

impl HttpsClient {
    pub fn new() -> Self {
        Self {
            tls_config: build_tls_client_config(),
            timeout: DEFAULT_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, HttpError> {
        self.request_with_redirects("GET", url, headers, None, 3)
    }

    pub fn post_json(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        json_body: &[u8],
    ) -> Result<HttpResponse, HttpError> {
        let mut all_headers = Vec::with_capacity(headers.len() + 1);
        all_headers.extend_from_slice(headers);
        all_headers.push(("Content-Type", "application/json"));
        self.request_with_redirects("POST", url, &all_headers, Some(json_body), 1)
    }

    pub fn post_form(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        form_body: &str,
    ) -> Result<HttpResponse, HttpError> {
        let mut all_headers = Vec::with_capacity(headers.len() + 1);
        all_headers.extend_from_slice(headers);
        all_headers.push(("Content-Type", "application/x-www-form-urlencoded"));
        self.request_with_redirects("POST", url, &all_headers, Some(form_body.as_bytes()), 1)
    }

    fn request_with_redirects(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        max_redirects: u8,
    ) -> Result<HttpResponse, HttpError> {
        let mut current_url = url.to_owned();
        let mut current_method = method;
        let mut current_body = body;

        for _ in 0..=max_redirects {
            let resp = self.request_once(current_method, &current_url, headers, current_body)?;
            if matches!(resp.status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = resp.header("location")
            {
                if loc.starts_with("https://") {
                    current_url = loc.to_owned();
                } else if loc.starts_with('/') {
                    let parsed = parse_https_url(&current_url)?;
                    current_url = format!("https://{}:{}{loc}", parsed.host, parsed.port);
                } else {
                    return Ok(resp);
                }
                if resp.status == 303 {
                    current_method = "GET";
                    current_body = None;
                }
                continue;
            }
            return Ok(resp);
        }
        Err(HttpError::TooManyRedirects)
    }

    fn request_once(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, HttpError> {
        let parsed = parse_https_url(url)?;
        let addr_str = format!("{}:{}", parsed.host, parsed.port);
        let addr = addr_str
            .to_socket_addrs()
            .map_err(|source| HttpError::Connect {
                host: parsed.host.clone(),
                source,
            })?
            .next()
            .ok_or_else(|| {
                HttpError::InvalidUrl(format!("no DNS addresses for {}", parsed.host))
            })?;

        let tcp = TcpStream::connect_timeout(&addr, self.timeout).map_err(|source| {
            HttpError::Connect {
                host: parsed.host.clone(),
                source,
            }
        })?;
        tcp.set_read_timeout(Some(self.timeout))?;
        tcp.set_write_timeout(Some(self.timeout))?;

        let server_name = ServerName::try_from(parsed.host.clone())
            .map_err(|e| HttpError::Tls(format!("invalid SNI {}: {e}", parsed.host)))?;
        let conn = ClientConnection::new(Arc::clone(&self.tls_config), server_name)
            .map_err(|e| HttpError::Tls(e.to_string()))?;
        let mut tls = StreamOwned::new(conn, tcp);

        let mut req = format!(
            "{method} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {DEFAULT_USER_AGENT}\r\nAccept: */*\r\nConnection: close\r\n",
            parsed.path_and_query, parsed.host
        );
        for (k, v) in headers {
            req.push_str(k);
            req.push_str(": ");
            req.push_str(v);
            req.push_str("\r\n");
        }
        if let Some(b) = body {
            req.push_str(&format!("Content-Length: {}\r\n", b.len()));
        }
        req.push_str("\r\n");

        tls.write_all(req.as_bytes())?;
        if let Some(b) = body {
            tls.write_all(b)?;
        }
        tls.flush()?;

        read_http_response(tls)
    }
}

impl Default for HttpsClient {
    fn default() -> Self {
        Self::new()
    }
}

pub fn read_http_response<R: Read>(reader: R) -> Result<HttpResponse, HttpError> {
    let mut br = BufReader::new(reader);
    let mut status_line = String::new();
    let n = br.read_line(&mut status_line)?;
    if n == 0 {
        return Err(HttpError::Protocol("empty HTTP response".into()));
    }
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| HttpError::Protocol(format!("malformed status line: {status_line:?}")))?;

    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;

    loop {
        let mut line = String::new();
        let bytes = br.read_line(&mut line)?;
        if bytes == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_owned();
            let val = v.trim().to_owned();
            if key.eq_ignore_ascii_case("content-length") {
                content_length = val.parse().ok();
            } else if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            }
            headers.push((key, val));
        }
    }

    let body = if is_chunked {
        decode_chunked_body(&mut br)?
    } else if let Some(len) = content_length {
        let mut buf = vec![0u8; len];
        br.read_exact(&mut buf)?;
        buf
    } else {
        let mut buf = Vec::new();
        let _ = br.read_to_end(&mut buf);
        buf
    };

    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn decode_chunked_body<R: BufRead>(br: &mut R) -> Result<Vec<u8>, HttpError> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = br.read_line(&mut size_line)?;
        if n == 0 {
            break;
        }
        let hex = size_line.trim().split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex, 16)
            .map_err(|_| HttpError::Protocol(format!("invalid chunk size: {hex:?}")))?;
        if chunk_len == 0 {
            break;
        }
        let start = out.len();
        out.resize(start + chunk_len, 0);
        br.read_exact(&mut out[start..])?;
        let mut crlf = [0u8; 2];
        let _ = br.read_exact(&mut crlf);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_https_urls_and_encodes_values() {
        let u = parse_https_url("https://usher.ttvnw.net/api/channel/hls/test.m3u8?a=1").unwrap();
        assert_eq!(u.host, "usher.ttvnw.net");
        assert_eq!(u.port, 443);
        assert_eq!(u.path_and_query, "/api/channel/hls/test.m3u8?a=1");
        assert_eq!(url_encode("{\"a\":\"b+c\"}"), "%7B%22a%22%3A%22b%2Bc%22%7D");
    }

    #[test]
    fn decodes_chunked_and_content_length_http_responses() {
        let raw_chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let resp = read_http_response(Cursor::new(&raw_chunked[..])).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body_text(), "hello world");

        let raw_cl = b"HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\n\r\noffline";
        let resp2 = read_http_response(Cursor::new(&raw_cl[..])).unwrap();
        assert_eq!(resp2.status, 404);
        assert_eq!(resp2.body_text(), "offline");
    }
}

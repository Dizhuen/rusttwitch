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
pub const DEFAULT_USER_AGENT: &str = "RustTwitch/0.5 (LG webOS 3.5; ARMv7)";
/// Hard memory cap on HTTP response bodies (8 MiB) to protect 32-bit ARMv7 TV RAM.
pub const MAX_RESPONSE_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_HEADER_LINE_BYTES: usize = 16 * 1024;
const MAX_HEADERS_COUNT: usize = 128;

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

fn contains_ctl_or_whitespace(s: &str) -> bool {
    s.bytes()
        .any(|b| b <= 0x20 || b == 0x7F || b == b'\r' || b == b'\n')
}

pub fn parse_https_url(url: &str) -> Result<ParsedUrl, HttpError> {
    if contains_ctl_or_whitespace(url) {
        return Err(HttpError::InvalidUrl(
            "URL contains control characters or whitespace".into(),
        ));
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| HttpError::InvalidUrl(format!("only https:// is supported: {url}")))?;
    // Strip URL fragment before splitting authority/path
    let rest_no_frag = rest.split('#').next().unwrap_or(rest);
    let (authority, path_and_query) = match rest_no_frag.find(['/', '?']) {
        Some(idx) => {
            let auth = &rest_no_frag[..idx];
            let tail = &rest_no_frag[idx..];
            if tail.starts_with('?') {
                (auth, format!("/{tail}"))
            } else {
                (auth, tail.to_owned())
            }
        }
        None => (rest_no_frag, "/".to_owned()),
    };
    if authority.is_empty() {
        return Err(HttpError::InvalidUrl("empty host".into()));
    }
    if authority.contains('@') {
        return Err(HttpError::InvalidUrl(
            "userinfo (@) is not permitted in URL authority".into(),
        ));
    }
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6, tail)) = after_open.split_once(']') else {
            return Err(HttpError::InvalidUrl("unterminated IPv6 literal".into()));
        };
        if ipv6.is_empty() {
            return Err(HttpError::InvalidUrl("empty IPv6 host".into()));
        }
        let port = if tail.is_empty() {
            443
        } else if let Some(p) = tail.strip_prefix(':') {
            parse_port(p)?
        } else {
            return Err(HttpError::InvalidUrl(format!(
                "invalid IPv6 authority suffix: {tail}"
            )));
        };
        (ipv6.to_owned(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        if h.is_empty() {
            return Err(HttpError::InvalidUrl("empty host".into()));
        }
        let port = parse_port(p)?;
        (h.to_owned(), port)
    } else {
        (authority.to_owned(), 443)
    };
    if host.is_empty() {
        return Err(HttpError::InvalidUrl("empty host".into()));
    }
    Ok(ParsedUrl {
        host,
        port,
        path_and_query,
    })
}

fn parse_port(p: &str) -> Result<u16, HttpError> {
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return Err(HttpError::InvalidUrl(format!("invalid port: {p}")));
    }
    let port_num = p
        .parse::<u16>()
        .map_err(|_| HttpError::InvalidUrl(format!("invalid port: {p}")))?;
    if port_num == 0 {
        return Err(HttpError::InvalidUrl("port 0 is invalid".into()));
    }
    Ok(port_num)
}

fn validate_header_token(name: &str, value: &str) -> Result<(), HttpError> {
    if name.is_empty()
        || name
            .bytes()
            .any(|b| b <= 0x20 || b == b':' || b == 0x7F || b == b'\r' || b == b'\n')
    {
        return Err(HttpError::Protocol(format!(
            "invalid header name: {name:?}"
        )));
    }
    if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(HttpError::Protocol(format!(
            "invalid header value for {name:?}"
        )));
    }
    Ok(())
}

fn is_sensitive_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("cookie")
        || name.eq_ignore_ascii_case("proxy-authorization")
        || name.eq_ignore_ascii_case("client-id")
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

    /// Fetches `https://` URLs via TLS, or loopback-only `http://127.0.0.1` / `http://localhost`
    /// URLs for local HLS stream testing. External plaintext `http://` is rejected.
    pub fn get_any(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, HttpError> {
        if url.starts_with("https://") {
            return self.get(url, headers);
        }
        let Some(rest) = url.strip_prefix("http://") else {
            return Err(HttpError::InvalidUrl(format!("unsupported scheme: {url}")));
        };
        if contains_ctl_or_whitespace(url) {
            return Err(HttpError::InvalidUrl(
                "URL contains control characters or whitespace".into(),
            ));
        }
        for (k, v) in headers {
            validate_header_token(k, v)?;
        }
        let rest_no_frag = rest.split('#').next().unwrap_or(rest);
        let (authority, path_and_query) = match rest_no_frag.find(['/', '?']) {
            Some(idx) => {
                let auth = &rest_no_frag[..idx];
                let tail = &rest_no_frag[idx..];
                if tail.starts_with('?') {
                    (auth, format!("/{tail}"))
                } else {
                    (auth, tail.to_owned())
                }
            }
            None => (rest_no_frag, "/".to_owned()),
        };
        let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
            (h.to_owned(), parse_port(p)?)
        } else {
            (authority.to_owned(), 80)
        };
        if !matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]") {
            return Err(HttpError::InvalidUrl(format!(
                "plaintext http:// is restricted to loopback hosts, got: {host}"
            )));
        }
        let addr_str = format!("{host}:{port}");
        let addr = addr_str
            .to_socket_addrs()
            .map_err(|source| HttpError::Connect {
                host: host.clone(),
                source,
            })?
            .next()
            .ok_or_else(|| HttpError::InvalidUrl(format!("no address for {host}")))?;
        let mut tcp = TcpStream::connect_timeout(&addr, self.timeout).map_err(|source| {
            HttpError::Connect {
                host: host.clone(),
                source,
            }
        })?;
        tcp.set_read_timeout(Some(self.timeout))?;
        tcp.set_write_timeout(Some(self.timeout))?;
        let mut req = format!(
            "GET {path_and_query} HTTP/1.1\r\nHost: {host}:{port}\r\nUser-Agent: {DEFAULT_USER_AGENT}\r\nAccept: */*\r\nConnection: close\r\n"
        );
        for (k, v) in headers {
            req.push_str(k);
            req.push_str(": ");
            req.push_str(v);
            req.push_str("\r\n");
        }
        req.push_str("\r\n");
        tcp.write_all(req.as_bytes())?;
        tcp.flush()?;
        read_http_response(tcp)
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
        let mut active_headers: Vec<(&str, &str)> = headers.to_vec();

        for _ in 0..=max_redirects {
            let prev_parsed = parse_https_url(&current_url)?;
            let resp =
                self.request_once(current_method, &current_url, &active_headers, current_body)?;
            if matches!(resp.status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = resp.header("location")
            {
                let next_url = if loc.starts_with("https://") {
                    loc.to_owned()
                } else if loc.starts_with('/') {
                    if prev_parsed.host.contains(':') {
                        format!("https://[{}]:{}{loc}", prev_parsed.host, prev_parsed.port)
                    } else {
                        format!("https://{}:{}{loc}", prev_parsed.host, prev_parsed.port)
                    }
                } else {
                    return Ok(resp);
                };
                let next_parsed = parse_https_url(&next_url)?;
                let same_origin = prev_parsed.host.eq_ignore_ascii_case(&next_parsed.host)
                    && prev_parsed.port == next_parsed.port;
                if !same_origin {
                    active_headers.retain(|(k, _)| !is_sensitive_header(k));
                }
                if resp.status == 303
                    || (matches!(resp.status, 301 | 302) && current_method == "POST")
                {
                    current_method = "GET";
                    current_body = None;
                    active_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-type"));
                }
                current_url = next_url;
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
        if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err(HttpError::Protocol(format!(
                "invalid HTTP method: {method:?}"
            )));
        }
        for (k, v) in headers {
            validate_header_token(k, v)?;
        }
        let parsed = parse_https_url(url)?;
        let addr_str = if parsed.host.contains(':') {
            format!("[{}]:{}", parsed.host, parsed.port)
        } else {
            format!("{}:{}", parsed.host, parsed.port)
        };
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

        let host_header = if parsed.port == 443 {
            if parsed.host.contains(':') {
                format!("[{}]", parsed.host)
            } else {
                parsed.host.clone()
            }
        } else if parsed.host.contains(':') {
            format!("[{}]:{}", parsed.host, parsed.port)
        } else {
            format!("{}:{}", parsed.host, parsed.port)
        };

        let mut req = format!(
            "{method} {} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: {DEFAULT_USER_AGENT}\r\nAccept: */*\r\nConnection: close\r\n",
            parsed.path_and_query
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

fn read_line_lossy_bounded<R: BufRead>(
    br: &mut R,
    max_bytes: usize,
) -> Result<Option<String>, HttpError> {
    let mut raw = Vec::new();
    let n = br
        .take((max_bytes + 1) as u64)
        .read_until(b'\n', &mut raw)?;
    if n == 0 {
        return Ok(None);
    }
    if raw.len() > max_bytes {
        return Err(HttpError::Protocol(
            "HTTP line exceeds maximum length".into(),
        ));
    }
    Ok(Some(String::from_utf8_lossy(&raw).into_owned()))
}

pub fn read_http_response<R: Read>(reader: R) -> Result<HttpResponse, HttpError> {
    let mut br = BufReader::new(reader);
    let Some(status_line) = read_line_lossy_bounded(&mut br, MAX_HEADER_LINE_BYTES)? else {
        return Err(HttpError::Protocol("empty HTTP response".into()));
    };
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| HttpError::Protocol(format!("malformed status line: {status_line:?}")))?;

    let mut headers = Vec::new();
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;

    while let Some(line) = read_line_lossy_bounded(&mut br, MAX_HEADER_LINE_BYTES)? {
        if line == "\r\n" || line == "\n" {
            break;
        }
        if headers.len() >= MAX_HEADERS_COUNT {
            return Err(HttpError::Protocol("too many HTTP headers".into()));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_owned();
            let val = v.trim().to_owned();
            if key.eq_ignore_ascii_case("content-length") {
                let parsed_len = val
                    .parse::<usize>()
                    .map_err(|_| HttpError::Protocol(format!("invalid Content-Length: {val:?}")))?;
                if parsed_len > MAX_RESPONSE_BODY_BYTES {
                    return Err(HttpError::Protocol(format!(
                        "Content-Length {parsed_len} exceeds {MAX_RESPONSE_BODY_BYTES} byte limit"
                    )));
                }
                content_length = Some(parsed_len);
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
        let mut limited = br.take((MAX_RESPONSE_BODY_BYTES + 1) as u64);
        limited.read_to_end(&mut buf)?;
        if buf.len() > MAX_RESPONSE_BODY_BYTES {
            return Err(HttpError::Protocol(format!(
                "response body exceeds {MAX_RESPONSE_BODY_BYTES} byte limit"
            )));
        }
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
    while let Some(size_line) = read_line_lossy_bounded(br, 1024)? {
        let hex = size_line.trim().split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex, 16)
            .map_err(|_| HttpError::Protocol(format!("invalid chunk size: {hex:?}")))?;
        if chunk_len == 0 {
            break;
        }
        let new_len = out
            .len()
            .checked_add(chunk_len)
            .ok_or_else(|| HttpError::Protocol("chunked body size overflow".into()))?;
        if new_len > MAX_RESPONSE_BODY_BYTES {
            return Err(HttpError::Protocol(format!(
                "chunked body exceeds {MAX_RESPONSE_BODY_BYTES} byte limit"
            )));
        }
        let start = out.len();
        out.resize(new_len, 0);
        br.read_exact(&mut out[start..])?;
        let mut crlf = [0u8; 2];
        br.read_exact(&mut crlf)?;
        if crlf != *b"\r\n" {
            return Err(HttpError::Protocol(
                "missing CRLF after chunk payload".into(),
            ));
        }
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

        let q = parse_https_url("https://example.com?x=1#frag").unwrap();
        assert_eq!(q.host, "example.com");
        assert_eq!(q.path_and_query, "/?x=1");

        let v6 = parse_https_url("https://[::1]:8443/live").unwrap();
        assert_eq!(v6.host, "::1");
        assert_eq!(v6.port, 8443);
        assert_eq!(v6.path_and_query, "/live");
    }

    #[test]
    fn rejects_crlf_userinfo_and_oversized_http_payloads() {
        assert!(parse_https_url("https://evil.com/\r\nX-Injected: 1").is_err());
        assert!(parse_https_url("https://user@evil.com/path").is_err());
        assert!(validate_header_token("X-Test", "val\r\nEvil: 1").is_err());

        let huge_cl = b"HTTP/1.1 200 OK\r\nContent-Length: 999999999999\r\n\r\n";
        assert!(read_http_response(Cursor::new(&huge_cl[..])).is_err());

        let overflow_chunk =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n";
        assert!(read_http_response(Cursor::new(&overflow_chunk[..])).is_err());

        let bad_crlf =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhelloXX0\r\n\r\n";
        assert!(read_http_response(Cursor::new(&bad_crlf[..])).is_err());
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

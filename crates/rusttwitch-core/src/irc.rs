//! Twitch IRCv3 parser and handshake helpers (zero external crates).

use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::{ChatBadge, ChatMessage, ChatSpan};

pub const TWITCH_IRC_HOST: &str = "irc.chat.twitch.tv";
pub const TWITCH_IRC_TLS_PORT: u16 = 6697;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IrcEvent {
    Ping(String),
    Message(ChatMessage),
    Notice(String),
    Connected,
    Ignored,
}

/// Builds anonymous read-only Twitch IRCv3 handshake lines (`justinfanXXXXX`).
pub fn anon_handshake_lines(channel_login: &str) -> Vec<String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(42_424);
    let nick_id = 10_000 + (nanos % 89_999);
    let ch = channel_login.trim().trim_start_matches('#').to_ascii_lowercase();
    vec![
        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n".to_string(),
        "PASS SCHMOOPIIE\r\n".to_string(),
        format!("NICK justinfan{nick_id}\r\n"),
        format!("JOIN #{ch}\r\n"),
    ]
}

/// Builds authenticated Contour A Twitch IRCv3 handshake lines.
pub fn auth_handshake_lines(user_login: &str, oauth_token: &str, channel_login: &str) -> Vec<String> {
    let ch = channel_login.trim().trim_start_matches('#').to_ascii_lowercase();
    let user = user_login.trim().to_ascii_lowercase();
    let tok = oauth_token.trim().trim_start_matches("oauth:");
    vec![
        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n".to_string(),
        format!("PASS oauth:{tok}\r\n"),
        format!("NICK {user}\r\n"),
        format!("JOIN #{ch}\r\n"),
    ]
}

/// Parses a single IRCv3 line (with or without trailing `\r\n`).
pub fn parse_irc_line(raw: &str) -> IrcEvent {
    let line = raw.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return IrcEvent::Ignored;
    }

    if let Some(rest) = line.strip_prefix("PING ") {
        let token = rest.trim_start_matches(':').to_string();
        return IrcEvent::Ping(token);
    }

    let mut cursor = line;
    let mut tags_str = "";
    if let Some(after_at) = cursor.strip_prefix('@') {
        if let Some(space_idx) = after_at.find(' ') {
            tags_str = &after_at[..space_idx];
            cursor = after_at[space_idx + 1..].trim_start();
        }
    }

    let mut prefix = "";
    if let Some(after_colon) = cursor.strip_prefix(':') {
        if let Some(space_idx) = after_colon.find(' ') {
            prefix = &after_colon[..space_idx];
            cursor = after_colon[space_idx + 1..].trim_start();
        }
    }

    let (cmd, rest) = match cursor.find(' ') {
        Some(idx) => (&cursor[..idx], cursor[idx + 1..].trim_start()),
        None => (cursor, ""),
    };

    match cmd {
        "001" | "366" => IrcEvent::Connected,
        "PING" => IrcEvent::Ping(rest.trim_start_matches(':').to_string()),
        "NOTICE" => {
            let msg = rest.split_once(" :").map(|(_, t)| t).unwrap_or(rest);
            IrcEvent::Notice(msg.to_string())
        }
        "PRIVMSG" => {
            let text_raw = match rest.split_once(" :") {
                Some((_, t)) => t,
                None => return IrcEvent::Ignored,
            };
            let mut msg_id = String::new();
            let mut display_name = String::new();
            let mut color_rgb: Option<[u8; 3]> = None;
            let mut badges = Vec::new();
            let mut twitch_emotes_tag = "";

            if !tags_str.is_empty() {
                for kv in tags_str.split(';') {
                    if let Some((k, v)) = kv.split_once('=') {
                        match k {
                            "id" => msg_id = v.to_string(),
                            "display-name" if !v.is_empty() => {
                                display_name = unescape_irc_tag(v);
                            }
                            "color" if v.len() == 7 && v.starts_with('#') => {
                                color_rgb = parse_hex_rgb(&v[1..]);
                            }
                            "badges" if !v.is_empty() => {
                                parse_badges(v, &mut badges);
                            }
                            "emotes" if !v.is_empty() => {
                                twitch_emotes_tag = v;
                            }
                            _ => {}
                        }
                    }
                }
            }

            if display_name.is_empty() {
                display_name = prefix
                    .split('!')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("viewer")
                    .to_string();
            }
            let color = color_rgb.unwrap_or_else(|| default_author_color(&display_name));

            let (is_action, text) = if let Some(inner) = text_raw
                .strip_prefix("\x01ACTION ")
                .and_then(|s| s.strip_suffix('\x01'))
            {
                (true, inner.to_string())
            } else {
                (false, text_raw.to_string())
            };

            IrcEvent::Message(ChatMessage {
                id: msg_id,
                author: display_name,
                color_rgb: color,
                spans: build_twitch_emote_spans(&text, twitch_emotes_tag),
                text,
                badges,
                is_action,
                is_system: false,
            })
        }
        _ => IrcEvent::Ignored,
    }
}

fn parse_badges(raw: &str, out: &mut Vec<ChatBadge>) {
    for entry in raw.split(',') {
        let name = entry.split('/').next().unwrap_or("");
        match name {
            "broadcaster" => out.push(ChatBadge::Broadcaster),
            "moderator" => out.push(ChatBadge::Moderator),
            "vip" => out.push(ChatBadge::Vip),
            "subscriber" | "founder" => out.push(ChatBadge::Subscriber),
            "staff" | "admin" => out.push(ChatBadge::Staff),
            _ => {}
        }
    }
}

fn unescape_irc_tag(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(':') => out.push(';'),
                Some('s') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

pub fn default_author_color(name: &str) -> [u8; 3] {
    const PALETTE: &[[u8; 3]] = &[
        [255, 127, 80],  // Coral
        [30, 144, 255],  // DodgerBlue
        [0, 255, 127],   // SpringGreen
        [178, 34, 34],   // Firebrick
        [218, 165, 32],  // GoldenRod
        [95, 158, 160],  // CadetBlue
        [255, 105, 180], // HotPink
        [138, 43, 226],  // BlueViolet
        [46, 139, 87],   // SeaGreen
        [255, 69, 0],    // OrangeRed
    ];
    let mut h: usize = 5381;
    for b in name.bytes() {
        h = h.wrapping_mul(33).wrapping_add(b as usize);
    }
    PALETTE[h % PALETTE.len()]
}


pub const TWITCH_IRC_WS_HOST: &str = "irc-ws.chat.twitch.tv";
pub const TWITCH_IRC_WS_PORT: u16 = 443;

/// Minimal zero-dependency RFC 6455 WebSocket client over `TlsTcpStream` for Twitch IRC (`wss://irc-ws.chat.twitch.tv:443`).
pub struct TwitchWsClient {
    stream: crate::tls_stream::TlsTcpStream,
    mask_state: u32,
}

impl TwitchWsClient {
    pub fn connect(connect_timeout: std::time::Duration, read_timeout: Option<std::time::Duration>) -> std::io::Result<Self> {
        use std::io::{Read, Write};
        let mut stream = crate::tls_stream::TlsTcpStream::connect(
            TWITCH_IRC_WS_HOST,
            TWITCH_IRC_WS_PORT,
            connect_timeout,
            Some(std::time::Duration::from_secs(6)),
        )?;
        let req = concat!(
            "GET / HTTP/1.1\r\n",
            "Host: irc-ws.chat.twitch.tv\r\n",
            "Upgrade: websocket\r\n",
            "Connection: Upgrade\r\n",
            "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n",
            "Sec-WebSocket-Version: 13\r\n",
            "User-Agent: RustTwitch/0.9\r\n",
            "\r\n"
        );
        stream.write_all(req.as_bytes())?;
        // Read HTTP 101 response headers until CRLFCRLF
        let mut hdr = Vec::with_capacity(512);
        let mut byte = [0u8; 1];
        while hdr.len() < 8192 {
            let n = stream.read(&mut byte)?;
            if n == 0 {
                return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "WS handshake EOF"));
            }
            hdr.push(byte[0]);
            if hdr.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        let hdr_str = String::from_utf8_lossy(&hdr);
        if !hdr_str.starts_with("HTTP/1.1 101") && !hdr_str.starts_with("HTTP/1.0 101") {
            let first_line = hdr_str.lines().next().unwrap_or("");
            return Err(std::io::Error::other(format!("WS upgrade rejected: {first_line}")));
        }
        // Switch to short poll timeout for responsive stop checks
        stream.set_poll_timeout(read_timeout);
        Ok(Self {
            stream,
            mask_state: 0x1357_9BDF,
        })
    }

    pub fn send_text(&mut self, text: &str) -> std::io::Result<()> {
        self.send_frame(0x1, text.as_bytes())
    }

    fn send_frame(&mut self, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        self.mask_state = self.mask_state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mask = self.mask_state.to_be_bytes();
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | (opcode & 0x0F));
        let len = payload.len();
        if len < 126 {
            frame.push(0x80 | (len as u8));
        } else if len <= 65535 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(len as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, &b) in payload.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        self.stream.write_all(&frame)
    }

    fn read_exact_blocking(&mut self, buf: &mut [u8]) -> std::io::Result<()> {
        use std::io::Read;
        let mut off = 0;
        while off < buf.len() {
            match self.stream.read(&mut buf[off..]) {
                Ok(0) => return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "WS EOF")),
                Ok(n) => off += n,
                Err(e) if off == 0 && (e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut) => {
                    return Err(e);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Reads the next WebSocket text message (reassembling fragmented RFC 6455 frames).
    pub fn read_text(&mut self) -> std::io::Result<Option<String>> {
        let mut assembled: Vec<u8> = Vec::new();
        let mut in_text_msg = false;
        loop {
            let mut hdr = [0u8; 2];
            self.read_exact_blocking(&mut hdr)?;
            let fin = (hdr[0] & 0x80) != 0;
            let opcode = hdr[0] & 0x0F;
            let masked = (hdr[1] & 0x80) != 0;
            let mut len = (hdr[1] & 0x7F) as u64;
            if len == 126 {
                let mut ext = [0u8; 2];
                self.read_exact_blocking(&mut ext)?;
                len = u16::from_be_bytes(ext) as u64;
            } else if len == 127 {
                let mut ext = [0u8; 8];
                self.read_exact_blocking(&mut ext)?;
                len = u64::from_be_bytes(ext);
            }
            if len > 2 * 1024 * 1024 || assembled.len() as u64 + len > 2 * 1024 * 1024 {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "WS frame too large"));
            }
            let mut mask = [0u8; 4];
            if masked {
                self.read_exact_blocking(&mut mask)?;
            }
            let mut payload = vec![0u8; len as usize];
            if len > 0 {
                self.read_exact_blocking(&mut payload)?;
                if masked {
                    for (i, b) in payload.iter_mut().enumerate() {
                        *b ^= mask[i & 3];
                    }
                }
            }
            match opcode {
                0x1 => {
                    if fin && !in_text_msg {
                        return Ok(Some(String::from_utf8_lossy(&payload).into_owned()));
                    }
                    assembled.clear();
                    assembled.extend_from_slice(&payload);
                    in_text_msg = true;
                    if fin {
                        return Ok(Some(String::from_utf8_lossy(&assembled).into_owned()));
                    }
                }
                0x0 if in_text_msg => {
                    assembled.extend_from_slice(&payload);
                    if fin {
                        return Ok(Some(String::from_utf8_lossy(&assembled).into_owned()));
                    }
                }
                0x8 => return Ok(None), // Close
                0x9 => {
                    let _ = self.send_frame(0xA, &payload); // Pong
                }
                _ => {}
            }
        }
    }
}


fn build_twitch_emote_spans(text: &str, emotes_tag: &str) -> Vec<ChatSpan> {
    if emotes_tag.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut ranges: Vec<(usize, usize, String)> = Vec::new();
    for entry in emotes_tag.split('/') {
        let Some((id, spans_str)) = entry.split_once(':') else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        for span in spans_str.split(',') {
            let Some((s, e)) = span.split_once('-') else {
                continue;
            };
            if let (Ok(start), Ok(end)) = (s.parse::<usize>(), e.parse::<usize>()) {
                if start <= end && end < chars.len() {
                    ranges.push((start, end, id.to_string()));
                }
            }
        }
    }
    if ranges.is_empty() {
        return Vec::new();
    }
    ranges.sort_by_key(|r| r.0);
    let mut out = Vec::new();
    let mut cur = 0usize;
    for (start, end, id) in ranges {
        if start < cur {
            continue;
        }
        if start > cur {
            let seg: String = chars[cur..start].iter().collect();
            if !seg.trim().is_empty() {
                out.push(ChatSpan::Text(seg.trim().to_string()));
            }
        }
        let name: String = chars[start..=end].iter().collect();
        out.push(ChatSpan::Emote {
            name,
            url: format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/static/dark/1.0"),
        });
        cur = end + 1;
    }
    if cur < chars.len() {
        let seg: String = chars[cur..].iter().collect();
        if !seg.trim().is_empty() {
            out.push(ChatSpan::Text(seg.trim().to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ping_and_privmsg_with_tags() {
        assert_eq!(
            parse_irc_line("PING :tmi.twitch.tv\r\n"),
            IrcEvent::Ping("tmi.twitch.tv".to_string())
        );

        let line = "@badges=broadcaster/1,subscriber/12;color=#9146FF;display-name=IlloJuan;id=abc-1 :illojuan!illojuan@illojuan.tmi.twitch.tv PRIVMSG #illojuan :Привет чат! Pog\r\n";
        match parse_irc_line(line) {
            IrcEvent::Message(m) => {
                assert_eq!(m.author, "IlloJuan");
                assert_eq!(m.color_rgb, [0x91, 0x46, 0xFF]);
                assert_eq!(m.text, "Привет чат! Pog");
                assert_eq!(m.badges, vec![ChatBadge::Broadcaster, ChatBadge::Subscriber]);
                assert!(!m.is_action);
            }
            other => panic!("unexpected event: {:?}", other),
        }
    }

    #[test]
    fn parses_ctcp_action() {
        let line = "@display-name=Viewer :viewer!v@v.tmi.twitch.tv PRIVMSG #ch :\x01ACTION waves hello\x01\r\n";
        match parse_irc_line(line) {
            IrcEvent::Message(m) => {
                assert!(m.is_action);
                assert_eq!(m.text, "waves hello");
            }
            other => panic!("unexpected: {:?}", other),
        }
    }
}

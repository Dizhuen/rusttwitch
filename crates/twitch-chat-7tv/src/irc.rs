//! Live Twitch IRCv3 (anonymous `justinfan` read-only) parser & protocol helpers.

/// Parsed Twitch IRC `PRIVMSG` chat message ready for UI & 7TV tokenization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrcChatMessage {
    pub channel: String,
    pub author: String,
    pub color_rgb: [u8; 3],
    pub text: String,
    pub is_mod: bool,
    pub is_sub: bool,
    pub is_broadcaster: bool,
    pub is_action: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrcEvent {
    Ping(String),
    Chat(IrcChatMessage),
    Notice(String),
}

/// Returns the standard anonymous Twitch IRCv3 handshake lines for read-only chat.
pub fn anon_handshake_lines(channel_login: &str, random_suffix: u32) -> [String; 4] {
    let nick = format!("justinfan{}", 10_000 + (random_suffix % 89_999));
    let ch = channel_login
        .trim()
        .trim_start_matches('#')
        .to_ascii_lowercase();
    [
        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n".to_owned(),
        "PASS SCHMOOPIIE\r\n".to_owned(),
        format!("NICK {nick}\r\n"),
        format!("JOIN #{ch}\r\n"),
    ]
}

fn unescape_irc_tag(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some(':') => out.push(';'),
                Some('s') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_hex_color(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#')?;
    if h.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&h[0..2], 16).ok()?;
    let g = u8::from_str_radix(&h[2..4], 16).ok()?;
    let b = u8::from_str_radix(&h[4..6], 16).ok()?;
    Some([r, g, b])
}

fn default_author_color(name: &str) -> [u8; 3] {
    const PALETTE: [[u8; 3]; 8] = [
        [145, 71, 255],
        [0, 212, 116],
        [255, 168, 76],
        [78, 198, 255],
        [255, 105, 180],
        [154, 205, 50],
        [255, 127, 80],
        [138, 180, 248],
    ];
    let hash = name.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(usize::from(b))
    });
    PALETTE[hash % PALETTE.len()]
}

/// Parses a single IRCv3 line from Twitch TMI (`PING`, `PRIVMSG`, `NOTICE`).
pub fn parse_irc_line(raw: &str) -> Option<IrcEvent> {
    let line = raw.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return None;
    }
    if let Some(rest) = line.strip_prefix("PING ") {
        return Some(IrcEvent::Ping(rest.trim_start_matches(':').to_owned()));
    }

    let (tags_part, rest) = if let Some(after_at) = line.strip_prefix('@') {
        let (t, r) = after_at.split_once(' ')?;
        (Some(t), r)
    } else {
        (None, line)
    };

    let (prefix, rest) = if let Some(after_colon) = rest.strip_prefix(':') {
        let (p, r) = after_colon.split_once(' ')?;
        (Some(p), r)
    } else {
        (None, rest)
    };

    let (cmd, after_cmd) = rest.split_once(' ')?;
    if cmd == "NOTICE" {
        let text = after_cmd
            .split_once(" :")
            .map(|(_, m)| m)
            .unwrap_or(after_cmd);
        return Some(IrcEvent::Notice(text.to_owned()));
    }
    if cmd != "PRIVMSG" {
        return None;
    }

    let (target, msg_raw) = after_cmd.split_once(" :")?;
    let channel = target.trim_start_matches('#').to_owned();

    let mut display_name = String::new();
    let mut color_rgb: Option<[u8; 3]> = None;
    let mut is_mod = false;
    let mut is_sub = false;
    let mut is_broadcaster = false;

    if let Some(tags) = tags_part {
        for kv in tags.split(';') {
            if let Some((k, v)) = kv.split_once('=') {
                match k {
                    "display-name" if !v.is_empty() => display_name = unescape_irc_tag(v),
                    "color" if !v.is_empty() => color_rgb = parse_hex_color(v),
                    "mod" => is_mod = v == "1",
                    "subscriber" => is_sub = v == "1",
                    "badges" => {
                        for badge in v.split(',') {
                            if badge.starts_with("broadcaster/") {
                                is_broadcaster = true;
                            } else if badge.starts_with("moderator/") {
                                is_mod = true;
                            } else if badge.starts_with("subscriber/") {
                                is_sub = true;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if display_name.is_empty() {
        display_name = prefix
            .and_then(|p| p.split('!').next())
            .unwrap_or("viewer")
            .to_owned();
    }
    let color_rgb = color_rgb.unwrap_or_else(|| default_author_color(&display_name));

    let (text, is_action) = if let Some(inner) = msg_raw
        .strip_prefix("\u{0001}ACTION ")
        .and_then(|s| s.strip_suffix('\u{0001}'))
    {
        (inner.to_owned(), true)
    } else {
        (msg_raw.to_owned(), false)
    };

    Some(IrcEvent::Chat(IrcChatMessage {
        channel,
        author: display_name,
        color_rgb,
        text,
        is_mod,
        is_sub,
        is_broadcaster,
        is_action,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_twitch_ircv3_privmsg_and_ping() {
        assert_eq!(
            parse_irc_line("PING :tmi.twitch.tv\r\n"),
            Some(IrcEvent::Ping("tmi.twitch.tv".into()))
        );
        let line = "@badges=broadcaster/1,subscriber/12;color=#9146FF;display-name=Dizhuen;mod=0 :dizhuen!dizhuen@dizhuen.tmi.twitch.tv PRIVMSG #dota2ti_ru :Привет чат! KEKW\r\n";
        let Some(IrcEvent::Chat(msg)) = parse_irc_line(line) else {
            panic!("expected chat message");
        };
        assert_eq!(msg.channel, "dota2ti_ru");
        assert_eq!(msg.author, "Dizhuen");
        assert_eq!(msg.color_rgb, [0x91, 0x46, 0xFF]);
        assert_eq!(msg.text, "Привет чат! KEKW");
        assert!(msg.is_broadcaster);
        assert!(msg.is_sub);
        assert!(!msg.is_action);
    }

    #[test]
    fn parses_ctcp_action_and_builds_anon_handshake() {
        let line =
            ":viewer!viewer@viewer.tmi.twitch.tv PRIVMSG #test :\u{0001}ACTION waves\u{0001}\r\n";
        let Some(IrcEvent::Chat(msg)) = parse_irc_line(line) else {
            panic!("expected action chat message");
        };
        assert!(msg.is_action);
        assert_eq!(msg.text, "waves");

        let hs = anon_handshake_lines("#ESL_CS2", 12345);
        assert!(hs[2].starts_with("NICK justinfan"));
        assert_eq!(hs[3], "JOIN #esl_cs2\r\n");
    }
}

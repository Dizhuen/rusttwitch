//! 7TV v3 REST client (global + channel emote sets) and chat message tokenizer.

use std::collections::HashMap;

use crate::http::{HttpClient, HttpRequest};
use crate::json::JsonValue;
use crate::models::{ChatSpan, EmoteDef};

/// Loaded 7TV emote lookup table keyed by emote token name.
#[derive(Debug, Clone, Default)]
pub struct SevenTvEmoteSet {
    pub emotes: HashMap<String, EmoteDef>,
}

/// Token produced when splitting a chat message against 7TV emotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatToken {
    Text(String),
    Emote {
        name: String,
        id: String,
        url: String,
        overlaid: Vec<String>,
    },
}

impl SevenTvEmoteSet {
    pub fn fetch_global(http: &dyn HttpClient) -> Self {
        let mut set = Self::default();
        let req = HttpRequest::get("https://7tv.io/v3/emote-sets/global").with_timeout_ms(4_500);
        if let Ok(resp) = http.execute(&req) {
            if resp.status == 200 {
                if let Ok(txt) = resp.text() {
                    if let Ok(v) = JsonValue::parse(&txt) {
                        set.ingest_emote_array(v.get("emotes"));
                    }
                }
            }
        }
        set
    }

    pub fn fetch_channel(&mut self, http: &dyn HttpClient, twitch_user_id: &str) {
        if twitch_user_id.trim().is_empty() {
            return;
        }
        let url = format!("https://7tv.io/v3/users/twitch/{twitch_user_id}");
        let req = HttpRequest::get(url).with_timeout_ms(4_500);
        if let Ok(resp) = http.execute(&req) {
            if resp.status == 200 {
                if let Ok(txt) = resp.text() {
                    if let Ok(v) = JsonValue::parse(&txt) {
                        self.ingest_emote_array(v.path(&["emote_set", "emotes"]));
                    }
                }
            }
        }
    }

    pub fn ingest_emote_array(&mut self, arr: Option<&JsonValue>) {
        let items = match arr.and_then(|v| v.as_array()) {
            Some(a) => a,
            None => return,
        };
        for item in items {
            let name = match item.get("name").and_then(|v| v.as_str()) {
                Some(n) if !n.is_empty() => n.to_string(),
                _ => continue,
            };
            let id = item
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }
            let flags = item.get("flags").and_then(|v| v.as_u64()).unwrap_or(0);
            let zero_width = (flags & 1) != 0;
            let animated = item
                .path(&["data", "animated"])
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let host_url = item
                .path(&["data", "host", "url"])
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let base = if host_url.starts_with("//") {
                format!("https:{host_url}")
            } else if host_url.starts_with("http") {
                host_url.to_string()
            } else {
                format!("https://cdn.7tv.app/emote/{id}")
            };

            // LG webOS 3.5 lacks libwebp.so! 7TV always provides 1x.png/2x.png for static
            // emotes and 1x.gif/2x.gif for animated emotes — prefer PNG/GIF so 100% of 7TV
            // emotes decode natively in pure Rust with zero external libraries.
            let mut has_1x_png = false;
            let mut has_2x_png = false;
            let mut has_1x_gif = false;
            let mut has_2x_gif = false;
            if let Some(files) = item.path(&["data", "host", "files"]).and_then(|v| v.as_array()) {
                for f in files {
                    if let Some(fname) = f.get("name").and_then(|v| v.as_str()) {
                        match fname {
                            "1x.png" => has_1x_png = true,
                            "2x.png" => has_2x_png = true,
                            "1x.gif" => has_1x_gif = true,
                            "2x.gif" => has_2x_gif = true,
                            _ => {}
                        }
                    }
                }
            }
            let url_1x = if has_1x_png {
                format!("{base}/1x.png")
            } else if has_1x_gif {
                format!("{base}/1x.gif")
            } else if has_2x_png {
                format!("{base}/2x.png")
            } else if has_2x_gif {
                format!("{base}/2x.gif")
            } else {
                format!("{base}/1x.webp")
            };
            let url_2x = if has_2x_png {
                format!("{base}/2x.png")
            } else if has_2x_gif {
                format!("{base}/2x.gif")
            } else if has_1x_png {
                format!("{base}/1x.png")
            } else if has_1x_gif {
                format!("{base}/1x.gif")
            } else {
                format!("{base}/2x.webp")
            };
            self.emotes.insert(
                name.clone(),
                EmoteDef {
                    id,
                    name,
                    url_1x,
                    url_2x,
                    zero_width,
                    animated,
                },
            );
        }
    }

    /// Tokenizes a chat line into text runs and 7TV emotes (stacking zero-width overlays).
    pub fn tokenize(&self, text: &str) -> Vec<ChatToken> {
        let mut out: Vec<ChatToken> = Vec::new();
        let mut pending_text = String::new();

        for raw_word in text.split_whitespace() {
            // Strip invisible Twitch duplicate-message tag U+E0000 if present.
            let word = raw_word.trim_matches('\u{E0000}');
            if word.is_empty() {
                continue;
            }
            if let Some(em) = self.emotes.get(word) {
                if em.zero_width {
                    if let Some(ChatToken::Emote { overlaid, .. }) = out.last_mut() {
                        if pending_text.is_empty() {
                            overlaid.push(em.name.clone());
                            continue;
                        }
                    }
                }
                if !pending_text.is_empty() {
                    out.push(ChatToken::Text(std::mem::take(&mut pending_text)));
                }
                out.push(ChatToken::Emote {
                    name: em.name.clone(),
                    id: em.id.clone(),
                    url: em.url_1x.clone(),
                    overlaid: Vec::new(),
                });
            } else {
                if !pending_text.is_empty() {
                    pending_text.push(' ');
                }
                pending_text.push_str(word);
            }
        }
        if !pending_text.is_empty() {
            out.push(ChatToken::Text(pending_text));
        }
        out
    }

    /// Applies 7TV emote matching over existing spans (preserving Twitch native emotes).
    pub fn apply_to_spans(&self, existing: &[ChatSpan], fallback_text: &str) -> Vec<ChatSpan> {
        let base_spans: Vec<ChatSpan> = if existing.is_empty() {
            vec![ChatSpan::Text(fallback_text.to_string())]
        } else {
            existing.to_vec()
        };
        if self.emotes.is_empty() {
            return base_spans;
        }
        let mut out = Vec::new();
        for sp in base_spans {
            match sp {
                ChatSpan::Emote { .. } => out.push(sp),
                ChatSpan::Text(t) => {
                    for tok in self.tokenize(&t) {
                        match tok {
                            ChatToken::Text(s) => out.push(ChatSpan::Text(s)),
                            ChatToken::Emote { name, url, .. } => {
                                out.push(ChatSpan::Emote { name, url });
                            }
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_emotes_and_zero_width_overlays() {
        let mut set = SevenTvEmoteSet::default();
        set.emotes.insert(
            "KEKW".to_string(),
            EmoteDef {
                id: "1".to_string(),
                name: "KEKW".to_string(),
                url_1x: "https://cdn.7tv.app/emote/1/1x.png".to_string(),
                url_2x: "https://cdn.7tv.app/emote/1/2x.png".to_string(),
                zero_width: false,
                animated: false,
            },
        );
        set.emotes.insert(
            "cvHazmat".to_string(),
            EmoteDef {
                id: "2".to_string(),
                name: "cvHazmat".to_string(),
                url_1x: "https://cdn.7tv.app/emote/2/1x.gif".to_string(),
                url_2x: "https://cdn.7tv.app/emote/2/2x.gif".to_string(),
                zero_width: true,
                animated: true,
            },
        );

        let toks = set.tokenize("hello world KEKW cvHazmat nice");
        assert_eq!(toks.len(), 3);
        assert_eq!(toks[0], ChatToken::Text("hello world".to_string()));
        match &toks[1] {
            ChatToken::Emote { name, overlaid, .. } => {
                assert_eq!(name, "KEKW");
                assert_eq!(overlaid, &vec!["cvHazmat".to_string()]);
            }
            _ => panic!("expected emote"),
        }
        assert_eq!(toks[2], ChatToken::Text("nice".to_string()));
    }
}

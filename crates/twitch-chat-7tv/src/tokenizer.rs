use crate::flags::{UNICODE_TAG_0, normalize_is_zero_width};
use indexmap::IndexMap;
use std::collections::HashMap;
use twitch_types::WireEmoteV3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatToken {
    Text(String),
    Emote {
        base: WireEmoteV3,
        overlaid: IndexMap<String, WireEmoteV3>,
        blur_base: bool,
    },
}

pub fn tokenize_message(
    text: &str,
    emotes: &HashMap<String, WireEmoteV3>,
    blur_unlisted: bool,
) -> Vec<ChatToken> {
    let mut tokens: Vec<ChatToken> = Vec::new();
    for raw_word in text.split_whitespace() {
        let word: String = raw_word.chars().filter(|&c| c != UNICODE_TAG_0).collect();
        if let Some(emote) = emotes.get(&word) {
            let is_zw = normalize_is_zero_width(emote.active_flags, emote.model_flags);
            if is_zw && let Some(ChatToken::Emote { overlaid, .. }) = tokens.last_mut() {
                overlaid
                    .entry(emote.name.clone())
                    .or_insert_with(|| emote.clone());
                continue;
            }
            tokens.push(ChatToken::Emote {
                blur_base: blur_unlisted && !emote.listed,
                base: emote.clone(),
                overlaid: IndexMap::new(),
            });
        } else {
            tokens.push(ChatToken::Text(word));
        }
    }
    tokens
}

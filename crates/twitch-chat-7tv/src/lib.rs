pub mod irc;
pub use irc::{IrcChatMessage, IrcEvent, anon_handshake_lines, parse_irc_line};
pub mod event_api;
pub mod flags;
pub mod mod_slider;
pub mod paint;
pub mod tokenizer;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use twitch_types::WireEmoteV3;

    #[test]
    fn zero_width_normalizes_both_flag_enums() {
        assert!(flags::normalize_is_zero_width(
            flags::active_emote_flags::ZERO_WIDTH,
            0
        ));
        assert!(flags::normalize_is_zero_width(
            0,
            flags::emote_model_flags::ZERO_WIDTH
        ));
        assert!(!flags::normalize_is_zero_width(
            flags::active_emote_flags::PENDING,
            0
        ));
    }

    #[test]
    fn tokenizer_stacks_and_deduplicates_zero_width_overlays() {
        let mut emotes = HashMap::new();
        emotes.insert(
            "KEKW".to_owned(),
            WireEmoteV3 {
                id: "1".into(),
                name: "KEKW".into(),
                active_flags: 0,
                model_flags: 0,
                animated: false,
                listed: true,
                host_url: "https://cdn.7tv.app/emote/1".into(),
            },
        );
        emotes.insert(
            "SantaHat".to_owned(),
            WireEmoteV3 {
                id: "2".into(),
                name: "SantaHat".into(),
                active_flags: 0,
                model_flags: flags::emote_model_flags::ZERO_WIDTH,
                animated: false,
                listed: true,
                host_url: "https://cdn.7tv.app/emote/2".into(),
            },
        );
        let msg = format!("KEKW{} SantaHat SantaHat", flags::UNICODE_TAG_0);
        let tokens = tokenizer::tokenize_message(&msg, &emotes, true);
        assert_eq!(tokens.len(), 1);
        match &tokens[0] {
            tokenizer::ChatToken::Emote {
                base,
                overlaid,
                blur_base,
            } => {
                assert_eq!(base.name, "KEKW");
                assert_eq!(overlaid.len(), 1);
                assert!(overlaid.contains_key("SantaHat"));
                assert!(!blur_base);
            }
            _ => panic!("expected Emote token"),
        }
    }

    #[test]
    fn mod_slider_and_duration_formatter_match_spec() {
        assert_eq!(
            mod_slider::eval_mod_slider(-50.0, false),
            mod_slider::ModSliderDecision::Unban
        );
        assert_eq!(
            mod_slider::eval_mod_slider(10.0, false),
            mod_slider::ModSliderDecision::None
        );
        assert_eq!(
            mod_slider::eval_mod_slider(60.0, false),
            mod_slider::ModSliderDecision::Delete
        );
        assert_eq!(
            mod_slider::eval_mod_slider(350.0, false),
            mod_slider::ModSliderDecision::BanPermanent
        );
        assert_eq!(mod_slider::format_ban_duration(90_061), "1d1h1m1s");
        assert!(mod_slider::can_moderate(
            mod_slider::ChatRole::Broadcaster,
            mod_slider::ChatRole::Moderator
        ));
        assert!(!mod_slider::can_moderate(
            mod_slider::ChatRole::Moderator,
            mod_slider::ChatRole::Broadcaster
        ));
    }
}

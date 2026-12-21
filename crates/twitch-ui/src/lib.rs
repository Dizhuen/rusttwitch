pub mod app_ui;
pub use app_ui::{
    AppUiState, FocusZone, NavTab, PreviewChatLine, RuntimeDiagnostics, StreamCard, UiAction,
    UiOutcome, build_frame,
};

use std::collections::VecDeque;
use twitch_types::WireChatMessage;

/// All 11 timeout presets from `UserCardMod.vue:94`.
pub const USER_CARD_TIMEOUT_PRESETS: [&str; 11] = [
    "1s", "30s", "1m", "10m", "30m", "1h", "4h", "12h", "1d", "7d", "14d",
];

/// All 8 required OAuth scopes for Twitch EventSub `channel.moderate` v2 (RFD 0003 P3-C5).
pub const CHANNEL_MODERATE_V2_SCOPES: [&str; 8] = [
    "moderator:read:blocked_terms",
    "moderator:read:chat_settings",
    "moderator:read:unban_requests",
    "moderator:read:banned_users",
    "moderator:read:chat_messages",
    "moderator:read:moderators",
    "moderator:read:vips",
    "moderator:read:warnings",
];

/// Colon autocomplete limit (`limit = 25`, RFD 0003 P3-C4).
pub const COLON_AUTOCOMPLETE_LIMIT: usize = 25;

/// Complete 11-field `TrayProps` contract (`Tray.vue:10-32`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayProps {
    pub input_value_override: Option<String>,
    pub send_button_override: Option<String>,
    pub disable_commands: bool,
    pub disable_bits: bool,
    pub disable_paid_pinned_chat: bool,
    pub disable_chat: bool,
    pub has_custom_message_handler: bool,
    pub placeholder: Option<String>,
    pub modifier: bool,
    pub floating: bool,
    pub has_on_close: bool,
}

/// Two-slot `TrayStack` (`Primary` + `Modifier`, closes top-down on `Back`).
#[derive(Default)]
pub struct TrayStack {
    pub primary: Option<TrayProps>,
    pub modifier: Option<TrayProps>,
}

impl TrayStack {
    pub fn push(&mut self, props: TrayProps) {
        if props.modifier {
            self.modifier = Some(props);
        } else {
            self.primary = Some(props);
        }
    }

    pub fn close_top(&mut self) -> Option<TrayProps> {
        if self.modifier.is_some() {
            self.modifier.take()
        } else {
            self.primary.take()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModLogsSubState {
    Active,
    DegradedMissingScopes(Vec<String>),
}

/// Ring-buffered `ModLogsStore` matching `ModLogs.vue:130,135` (`moderator|broadcaster|staff`, `>200 -> 150`).
pub struct ModLogsStore {
    pub eventsub_state: ModLogsSubState,
    pub mod_messages: VecDeque<WireChatMessage>,
}

impl ModLogsStore {
    pub fn new() -> Self {
        Self {
            eventsub_state: ModLogsSubState::Active,
            mod_messages: VecDeque::with_capacity(201),
        }
    }

    pub fn push_if_authority(&mut self, msg: WireChatMessage) {
        let is_authority = msg
            .badges
            .iter()
            .any(|b| matches!(b.as_str(), "moderator" | "broadcaster" | "staff"));
        if !is_authority {
            return;
        }
        self.mod_messages.push_back(msg);
        if self.mod_messages.len() > 200 {
            let drain_count = self.mod_messages.len() - 150;
            self.mod_messages.drain(..drain_count);
        }
    }
}

impl Default for ModLogsStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_stack_closes_modifier_before_primary() {
        let mut stack = TrayStack::default();
        stack.push(TrayProps {
            modifier: false,
            send_button_override: Some("reply".into()),
            ..Default::default()
        });
        stack.push(TrayProps {
            modifier: true,
            disable_chat: true,
            ..Default::default()
        });
        assert!(stack.close_top().expect("mod").modifier);
        assert!(!stack.close_top().expect("primary").modifier);
        assert!(stack.close_top().is_none());
    }

    #[test]
    fn mod_logs_filters_authority_and_truncates_200_to_150() {
        let mut store = ModLogsStore::new();
        for i in 0..205 {
            store.push_if_authority(WireChatMessage {
                id: format!("{i}"),
                channel_id: "ch".into(),
                user_id: "u".into(),
                user_login: "mod".into(),
                display_name: "Mod".into(),
                color: None,
                badges: vec!["moderator".into()],
                text: "hi".into(),
                timestamp_ms: i as u64,
                is_action: false,
                is_deleted: false,
                reply_parent_msg_id: None,
            });
        }
        assert_eq!(store.mod_messages.len(), 154);
        // VIP alone is excluded (`ModLogs.vue:130`)
        store.push_if_authority(WireChatMessage {
            id: "vip".into(),
            channel_id: "ch".into(),
            user_id: "v".into(),
            user_login: "vip".into(),
            display_name: "VIP".into(),
            color: None,
            badges: vec!["vip".into()],
            text: "hi".into(),
            timestamp_ms: 999,
            is_action: false,
            is_deleted: false,
            reply_parent_msg_id: None,
        });
        assert_eq!(store.mod_messages.len(), 154);
    }
}

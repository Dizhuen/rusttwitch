use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireChatMessage {
    pub id: String,
    pub channel_id: String,
    pub user_id: String,
    pub user_login: String,
    pub display_name: String,
    pub color: Option<String>,
    pub badges: Vec<String>,
    pub text: String,
    pub timestamp_ms: u64,
    pub is_action: bool,
    pub is_deleted: bool,
    pub reply_parent_msg_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireChatBadge {
    pub set_id: String,
    pub version: String,
}

/// Inclusive Unicode scalar index range from IRCv3 `emotes` tag.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEmoteRange {
    pub emote_id: String,
    pub start_scalar: usize,
    pub end_scalar: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRoomState {
    #[serde(default)]
    pub emote_only: Option<bool>,
    #[serde(default)]
    pub followers_only_mins: Option<i32>,
    #[serde(default)]
    pub r9k: Option<bool>,
    #[serde(default)]
    pub slow_secs: Option<u32>,
    #[serde(default)]
    pub subs_only: Option<bool>,
    #[serde(default)]
    pub room_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireUserNoticeKind {
    Sub,
    Resub,
    SubGift,
    SubMysteryGift,
    Raid,
    Ritual,
    Announcement,
    SharedChatNotice,
    BitsBadgeTier,
    ViewerMilestone,
    Other(String),
}

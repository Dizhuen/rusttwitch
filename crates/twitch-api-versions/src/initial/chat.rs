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

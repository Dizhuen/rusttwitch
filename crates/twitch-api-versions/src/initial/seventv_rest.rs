use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEmoteV3 {
    pub id: String,
    pub name: String,
    pub active_flags: u32,
    pub model_flags: u32,
    pub animated: bool,
    pub listed: bool,
    pub host_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEmoteSetV3 {
    pub id: String,
    pub name: String,
    pub flags: u32,
    pub emotes: Vec<WireEmoteV3>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireUserLookupV3 {
    pub id: String,
    pub platform: String,
    pub username: String,
    pub emote_set_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WirePresenceReqV3 {
    pub kind: u8,
    pub passive: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub platform: String,
    pub channel_id: String,
}

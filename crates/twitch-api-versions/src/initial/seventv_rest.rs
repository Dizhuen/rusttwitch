use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEmoteFileV3 {
    pub name: String,
    #[serde(default)]
    pub static_name: Option<String>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub frame_count: u32,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub format: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEmoteHostV3 {
    pub url: String,
    #[serde(default)]
    pub files: Vec<WireEmoteFileV3>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEmoteDataV3 {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub flags: u32,
    #[serde(default)]
    pub animated: bool,
    #[serde(default)]
    pub listed: bool,
    pub host: WireEmoteHostV3,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireSevenTvUserConnection {
    pub id: String,
    pub platform: String,
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub emote_set_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireBttvEmote {
    pub id: String,
    pub code: String,
    #[serde(rename = "imageType", default)]
    pub image_type: String,
    #[serde(default)]
    pub animated: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireBttvUserResponse {
    #[serde(rename = "channelEmotes", default)]
    pub channel_emotes: Vec<WireBttvEmote>,
    #[serde(rename = "sharedEmotes", default)]
    pub shared_emotes: Vec<WireBttvEmote>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireFfzEmote {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub urls: BTreeMap<String, String>,
    #[serde(default)]
    pub animated: Option<BTreeMap<String, String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireFfzSet {
    pub id: u64,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub emoticons: Vec<WireFfzEmote>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireFfzRoomResponse {
    #[serde(default)]
    pub sets: BTreeMap<String, WireFfzSet>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEgVaultSubscription {
    pub active: bool,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub end_at: Option<String>,
    #[serde(default)]
    pub renew: bool,
    #[serde(default)]
    pub gifter: Option<String>,
}

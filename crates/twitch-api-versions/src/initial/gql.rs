use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackAccessToken {
    pub value: String,
    pub signature: String,
}

/// Parsed read-only view of `PlaybackAccessToken::value` JSON string (RFD 0002 P2-C2 §1.1).
///
/// Never re-serialize this struct to send to Usher — always forward the original raw
/// `PlaybackAccessToken::value` string so Twitch's HMAC signature stays valid.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackTokenValue {
    #[serde(default)]
    pub authorization: PlaybackAuthorization,
    #[serde(default)]
    pub chansub: Option<PlaybackChansub>,
    #[serde(default)]
    pub geoblock_reason: Option<String>,
    #[serde(default)]
    pub expires: u64,
    #[serde(default)]
    pub hide_ads: bool,
    #[serde(default)]
    pub https_required: bool,
    #[serde(default)]
    pub private: Option<PlaybackPrivate>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackAuthorization {
    #[serde(default)]
    pub forbidden: bool,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackChansub {
    #[serde(default)]
    pub restricted_bitrates: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaybackPrivate {
    #[serde(default)]
    pub allowed_to_view: bool,
}

/// `data.clip` payload from `VideoAccessToken_Clip` (RFD 0002 P2-C2 §4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipAccessTokenData {
    pub id: String,
    #[serde(rename = "playbackAccessToken")]
    pub playback_access_token: PlaybackAccessToken,
    #[serde(rename = "videoQualities", default)]
    pub video_qualities: Vec<ClipVideoQuality>,
}

/// Single MP4 quality entry on a Twitch Clip (`frame_rate` is often `0` in live responses).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipVideoQuality {
    pub quality: String,
    #[serde(rename = "frameRate", default)]
    pub frame_rate: f64,
    #[serde(rename = "sourceURL")]
    pub source_url: String,
}

/// Generic full-text GQL request body.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GqlRequest {
    #[serde(rename = "operationName")]
    pub operation_name: String,
    pub query: String,
    #[serde(default)]
    pub variables: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GqlError {
    pub message: String,
    #[serde(default)]
    pub path: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GqlResponse<T> {
    pub data: Option<T>,
    #[serde(default)]
    pub errors: Vec<GqlError>,
}

/// Browse/search/channel GQL projection DTOs for anonymous & viewer discovery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GqlCategoryInfo {
    pub id: String,
    pub name: String,
    #[serde(rename = "displayName", default)]
    pub display_name: String,
    #[serde(rename = "boxArtURL", default)]
    pub box_art_url: String,
    #[serde(rename = "viewersCount", default)]
    pub viewers_count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GqlChannelInfo {
    pub id: String,
    pub login: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "profileImageURL", default)]
    pub profile_image_url: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub is_live: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GqlStreamCard {
    pub id: String,
    pub broadcaster_id: String,
    pub broadcaster_login: String,
    pub broadcaster_name: String,
    pub title: String,
    #[serde(default)]
    pub game_name: String,
    #[serde(default)]
    pub viewers_count: u64,
    #[serde(default)]
    pub preview_image_url: String,
    #[serde(default)]
    pub language: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GqlSearchResult {
    #[serde(default)]
    pub channels: Vec<GqlChannelInfo>,
    #[serde(default)]
    pub categories: Vec<GqlCategoryInfo>,
    #[serde(default)]
    pub live_streams: Vec<GqlStreamCard>,
}

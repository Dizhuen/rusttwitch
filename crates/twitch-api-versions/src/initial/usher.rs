use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HlsPlaylistParams {
    pub channel_login: String,
    pub token: String,
    pub sig: String,
    pub allow_source: bool,
    pub fast_bread: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackSnapshot {
    pub width: u32,
    pub height: u32,
    pub fps: f32,
    pub throughput_kbps: u32,
    pub buffer_ms: u32,
    pub latency_ms: u32,
    pub dropped_frames: u64,
    pub backend: String,
}

/// Full query parameters for Usher live channel playlist (`usher.ttvnw.net/api/channel/hls/...`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsherLiveParams {
    pub channel_login: String,
    pub raw_token: String,
    pub sig: String,
    pub allow_source: bool,
    pub allow_audio_only: bool,
    pub fast_bread: bool,
    pub playlist_include_framerate: bool,
    pub reassignments_supported: bool,
    pub supported_codecs: String,
    pub p: u32,
    pub play_session_id: String,
    pub transcode_mode: String,
}

/// Query parameters for Usher VOD playlist (`usher.ttvnw.net/vod/{id}.m3u8`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsherVodParams {
    pub vod_id: String,
    pub raw_nauth: String,
    pub nauthsig: String,
    pub allow_source: bool,
    pub playlist_include_framerate: bool,
    pub supported_codecs: String,
    pub p: u32,
    pub play_session_id: String,
}

/// Parsed `#EXT-X-TWITCH-INFO` metadata attributes from a Twitch master playlist.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TwitchHlsInfo {
    #[serde(default)]
    pub node: Option<String>,
    #[serde(default)]
    pub manifest_node: Option<String>,
    #[serde(default)]
    pub cluster: Option<String>,
    #[serde(default)]
    pub manifest_cluster: Option<String>,
    #[serde(default)]
    pub serve_id: Option<String>,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub server_time: Option<String>,
    #[serde(default)]
    pub transcode_stack: Option<String>,
}

/// Parsed `#EXT-X-MEDIA:TYPE=VIDEO` / variant rendition metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HlsVideoRendition {
    pub group_id: String,
    pub name: String,
    pub autoselect: bool,
    pub is_default: bool,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub frame_rate_millihz: Option<u32>,
    #[serde(default)]
    pub bandwidth_bps: u64,
    #[serde(default)]
    pub codecs: Option<String>,
    #[serde(default)]
    pub uri: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HlsDateRangeClass {
    Timestamp,
    TwitchSession,
    TwitchStreamSource,
    TwitchTrigger,
    TwitchStitchedAd,
    Other(String),
}

/// Parsed `#EXT-X-DATERANGE` tag (used for `twitch-stitched-ad` ABR freeze and stream metadata).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlsDateRange {
    pub id: String,
    pub class: HlsDateRangeClass,
    pub start_date: String,
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
}

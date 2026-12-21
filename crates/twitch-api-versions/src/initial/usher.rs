use serde::{Deserialize, Serialize};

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

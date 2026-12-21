use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersistedQueryRequest {
    #[serde(rename = "operationName")]
    pub operation_name: String,
    pub variables: Value,
    pub extensions: PersistedQueryExtensions,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedQueryExtensions {
    #[serde(rename = "persistedQuery")]
    pub persisted_query: PersistedQueryMeta,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedQueryMeta {
    pub version: u8,
    #[serde(rename = "sha256Hash")]
    pub sha256_hash: String,
}

/// Optional VOD playback limits carried in `videoPlaybackAccessToken.value` (RFD 0002 P2-C2 §3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VodTokenLimits {
    #[serde(default)]
    pub maximum_resolution: Option<String>,
    #[serde(default)]
    pub maximum_video_bitrate_kbps: Option<u32>,
    #[serde(default)]
    pub maximum_resolution_reasons: Vec<String>,
    #[serde(default)]
    pub is_dvr: bool,
}

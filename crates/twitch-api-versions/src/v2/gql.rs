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

use serde::{Deserialize, Serialize};

/// Sealed OAuth 2.0 Device Code Flow session persisted in `WebOsSealedFiles` (RFD 0002 P2-C1 §6).
///
/// `Debug` is intentionally implemented in `crate::impls` to redact `access_token` and
/// `refresh_token`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSessionV1 {
    pub schema_version: u8,
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_unix: u64,
    pub refresh_token_issued_at_unix: u64,
    pub scopes: Vec<String>,
    pub user_id: String,
    pub login: String,
}

/// Response from `POST https://id.twitch.tv/oauth2/device` (RFC 8628).
///
/// `Debug` is implemented in `crate::impls` to redact `device_code`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// Response from `POST https://id.twitch.tv/oauth2/token` (DCF poll or refresh rotation).
///
/// `Debug` is implemented in `crate::impls` to redact `access_token` and `refresh_token`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthTokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    pub expires_in: u64,
    #[serde(default)]
    pub scope: Vec<String>,
    #[serde(default)]
    pub token_type: String,
}

/// Response from `GET https://id.twitch.tv/oauth2/validate`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenValidateResponse {
    pub client_id: String,
    pub login: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub user_id: String,
    pub expires_in: u64,
}

/// Error body returned by Twitch OAuth2 endpoints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthErrorResponse {
    #[serde(default)]
    pub status: Option<u16>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

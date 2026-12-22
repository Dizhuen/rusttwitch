//! Twitch OAuth 2.0 Device Code Flow (RFC 8628, Contour A — Public App Client-ID, RFD 0002 P2-C1).

use crate::TWITCH_OAUTH_DEVICE_URL;
use crate::http::{HttpError, HttpsClient, url_encode};
use serde::Deserialize;
use thiserror::Error;
use twitch_types::{DeviceCodeResponse, OAuthTokenResponse, TokenValidateResponse};

pub const TWITCH_OAUTH_TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
pub const TWITCH_OAUTH_VALIDATE_URL: &str = "https://id.twitch.tv/oauth2/validate";
pub const TWITCH_OAUTH_REVOKE_URL: &str = "https://id.twitch.tv/oauth2/revoke";

pub const DEFAULT_VIEWER_SCOPES: &str =
    "user:read:follows chat:read chat:edit user:read:chat user:write:chat";

/// Contour A Public App Client-ID (strictly separate from Contour B `WebGqlClientId`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicAppClientId(String);

impl PublicAppClientId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("HTTP error: {0}")]
    Http(#[from] HttpError),
    #[error("unauthorized (HTTP 401): {0}")]
    Unauthorized(String),
    #[error("invalid refresh token (rotated or expired)")]
    InvalidRefreshToken,
    #[error("transient auth server error (HTTP {0})")]
    Transient(u16),
    #[error("unexpected auth response {status}: {body}")]
    Unexpected { status: u16, body: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevicePollOutcome {
    Authorized(OAuthTokenResponse),
    Pending,
    SlowDown,
    Expired,
    Denied,
}

#[derive(Deserialize)]
struct OAuthErrorBody {
    #[serde(default)]
    message: String,
    #[serde(default)]
    error: String,
}

fn sanitize_oauth_error_body(body: &[u8]) -> String {
    if let Ok(parsed) = serde_json::from_slice::<OAuthErrorBody>(body) {
        let summary = match (parsed.error.trim(), parsed.message.trim()) {
            ("", "") => String::new(),
            (e, "") => e.to_owned(),
            ("", m) => m.to_owned(),
            (e, m) => format!("{e}: {m}"),
        };
        if !summary.is_empty() {
            return summary.chars().take(160).collect();
        }
    }
    "oauth error response".to_owned()
}

#[derive(Clone)]
pub struct TwitchAuthClient {
    http: HttpsClient,
    client_id: PublicAppClientId,
}

impl TwitchAuthClient {
    pub fn new(client_id: PublicAppClientId) -> Self {
        Self {
            http: HttpsClient::new(),
            client_id,
        }
    }

    pub fn start_device_flow(&self, scopes: &str) -> Result<DeviceCodeResponse, AuthError> {
        let form = format!(
            "client_id={}&scopes={}",
            url_encode(self.client_id.as_str()),
            url_encode(scopes)
        );
        let resp = self.http.post_form(TWITCH_OAUTH_DEVICE_URL, &[], &form)?;
        if resp.status == 200 {
            let parsed: DeviceCodeResponse =
                serde_json::from_slice(&resp.body).map_err(HttpError::from)?;
            Ok(parsed)
        } else if resp.status >= 500 {
            Err(AuthError::Transient(resp.status))
        } else {
            Err(AuthError::Unexpected {
                status: resp.status,
                body: sanitize_oauth_error_body(&resp.body),
            })
        }
    }

    pub fn poll_device_token(
        &self,
        device_code: &str,
        scopes: &str,
    ) -> Result<DevicePollOutcome, AuthError> {
        let form = format!(
            "client_id={}&scopes={}&device_code={}&grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code",
            url_encode(self.client_id.as_str()),
            url_encode(scopes),
            url_encode(device_code),
        );
        let resp = self.http.post_form(TWITCH_OAUTH_TOKEN_URL, &[], &form)?;
        classify_device_poll_response(resp.status, &resp.body)
    }

    pub fn validate_token(&self, access_token: &str) -> Result<TokenValidateResponse, AuthError> {
        let auth_hdr = format!("OAuth {access_token}");
        let resp = self
            .http
            .get(TWITCH_OAUTH_VALIDATE_URL, &[("Authorization", &auth_hdr)])?;
        match resp.status {
            200 => {
                let parsed: TokenValidateResponse =
                    serde_json::from_slice(&resp.body).map_err(HttpError::from)?;
                Ok(parsed)
            }
            401 => Err(AuthError::Unauthorized(sanitize_oauth_error_body(
                &resp.body,
            ))),
            500..=599 => Err(AuthError::Transient(resp.status)),
            other => Err(AuthError::Unexpected {
                status: other,
                body: sanitize_oauth_error_body(&resp.body),
            }),
        }
    }

    pub fn refresh_token(&self, refresh_token: &str) -> Result<OAuthTokenResponse, AuthError> {
        let form = format!(
            "client_id={}&grant_type=refresh_token&refresh_token={}",
            url_encode(self.client_id.as_str()),
            url_encode(refresh_token),
        );
        let resp = self.http.post_form(TWITCH_OAUTH_TOKEN_URL, &[], &form)?;
        match resp.status {
            200 => {
                let parsed: OAuthTokenResponse =
                    serde_json::from_slice(&resp.body).map_err(HttpError::from)?;
                Ok(parsed)
            }
            400 | 401 => Err(AuthError::InvalidRefreshToken),
            500..=599 => Err(AuthError::Transient(resp.status)),
            other => Err(AuthError::Unexpected {
                status: other,
                body: sanitize_oauth_error_body(&resp.body),
            }),
        }
    }

    pub fn revoke_token(&self, access_token: &str) -> Result<(), AuthError> {
        let form = format!(
            "client_id={}&token={}",
            url_encode(self.client_id.as_str()),
            url_encode(access_token),
        );
        let _ = self.http.post_form(TWITCH_OAUTH_REVOKE_URL, &[], &form)?;
        Ok(())
    }
}

pub fn classify_device_poll_response(
    status: u16,
    body: &[u8],
) -> Result<DevicePollOutcome, AuthError> {
    if status == 200 {
        let tok: OAuthTokenResponse = serde_json::from_slice(body).map_err(HttpError::from)?;
        return Ok(DevicePollOutcome::Authorized(tok));
    }
    if status == 400 {
        let err = serde_json::from_slice::<OAuthErrorBody>(body).unwrap_or(OAuthErrorBody {
            message: String::from_utf8_lossy(body).into_owned(),
            error: String::new(),
        });
        let combined = format!("{} {}", err.message, err.error).to_ascii_lowercase();
        if combined.contains("authorization_pending") {
            return Ok(DevicePollOutcome::Pending);
        }
        if combined.contains("slow_down") {
            return Ok(DevicePollOutcome::SlowDown);
        }
        if combined.contains("expired_token") || combined.contains("invalid device code") {
            return Ok(DevicePollOutcome::Expired);
        }
        if combined.contains("access_denied") {
            return Ok(DevicePollOutcome::Denied);
        }
    }
    if status >= 500 {
        return Err(AuthError::Transient(status));
    }
    Err(AuthError::Unexpected {
        status,
        body: sanitize_oauth_error_body(body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_dcf_poll_states() {
        assert_eq!(
            classify_device_poll_response(400, br#"{"message":"authorization_pending"}"#).unwrap(),
            DevicePollOutcome::Pending
        );
        assert_eq!(
            classify_device_poll_response(400, br#"{"message":"slow_down"}"#).unwrap(),
            DevicePollOutcome::SlowDown
        );
        assert_eq!(
            classify_device_poll_response(
                400,
                br#"{"status":400,"message":"invalid device code"}"#
            )
            .unwrap(),
            DevicePollOutcome::Expired
        );
        assert_eq!(
            classify_device_poll_response(400, br#"{"message":"access_denied"}"#).unwrap(),
            DevicePollOutcome::Denied
        );
    }

    #[test]
    fn sanitizes_unexpected_oauth_error_bodies() {
        let raw = br#"{"access_token":"secret_tok_123","message":"invalid_grant"}"#;
        let err = classify_device_poll_response(403, raw).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("invalid_grant"));
        assert!(!msg.contains("secret_tok_123"));
    }
}

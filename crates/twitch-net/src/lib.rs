pub mod auth;
pub mod gql;
pub mod http;

pub use auth::{
    AuthError, DEFAULT_VIEWER_SCOPES, DevicePollOutcome, PublicAppClientId,
    TWITCH_OAUTH_REVOKE_URL, TWITCH_OAUTH_TOKEN_URL, TWITCH_OAUTH_VALIDATE_URL, TwitchAuthClient,
};
pub use gql::{
    TwitchApiError, TwitchGqlClient, WebGqlClientId, build_usher_live_url_full,
    generate_play_session_id,
};
pub use http::{HttpError, HttpResponse, HttpsClient, ParsedUrl, parse_https_url, url_encode};

use rustls::{ClientConfig, RootCertStore};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const TWITCH_HELIX_BASE: &str = "https://api.twitch.tv/helix";
pub const TWITCH_GQL_ENDPOINT: &str = "https://gql.twitch.tv/gql";
pub const TWITCH_USHER_BASE: &str = "https://usher.ttvnw.net/api/channel/hls";
pub const TWITCH_OAUTH_DEVICE_URL: &str = "https://id.twitch.tv/oauth2/device";
pub const TWITCH_EVENTSUB_WS: &str = "wss://eventsub.wss.twitch.tv/ws";

#[allow(deprecated)]
pub fn build_tls_client_config() -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let cfg =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .expect("safe TLS versions")
            .with_root_certificates(roots)
            .with_no_client_auth();
    Arc::new(cfg)
}

pub struct RateBucket {
    capacity: u32,
    remaining: u32,
    reset_at: Instant,
}

impl RateBucket {
    pub fn new(capacity: u32) -> Self {
        Self {
            capacity,
            remaining: capacity,
            reset_at: Instant::now() + Duration::from_secs(60),
        }
    }

    pub fn try_acquire(&mut self, now: Instant) -> Result<(), Duration> {
        if now >= self.reset_at {
            self.remaining = self.capacity;
            self.reset_at = now + Duration::from_secs(60);
        }
        if self.remaining > 0 {
            self.remaining -= 1;
            Ok(())
        } else {
            Err(self.reset_at.saturating_duration_since(now))
        }
    }

    pub fn apply_429_reset(&mut self, retry_after: Duration, now: Instant) {
        self.remaining = 0;
        self.reset_at = now + retry_after;
    }
}

pub fn build_usher_hls_url(
    channel_login: &str,
    token: &str,
    sig: &str,
    fast_bread: bool,
) -> String {
    format!(
        "{TWITCH_USHER_BASE}/{channel_login}.m3u8?allow_source=true&fast_bread={fast_bread}&sig={sig}&token={token}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tls_config_initializes_with_webpki_roots() {
        let cfg = build_tls_client_config();
        assert!(cfg.enable_sni);
    }

    #[test]
    fn rate_bucket_enforces_429_reset() {
        let mut bucket = RateBucket::new(2);
        let now = Instant::now();
        assert!(bucket.try_acquire(now).is_ok());
        assert!(bucket.try_acquire(now).is_ok());
        assert!(bucket.try_acquire(now).is_err());
        bucket.apply_429_reset(Duration::from_secs(5), now);
        assert!(bucket.try_acquire(now + Duration::from_secs(6)).is_ok());
    }
}

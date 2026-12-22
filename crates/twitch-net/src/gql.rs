//! Twitch GQL (1st-party Web Contour B) and Usher Live/VOD HLS resolution (RFD 0002 P2-C1 & P2-C2).
//!
//! Strictly isolates `WebGqlClientId` (`kimne78kx3ncx6brgo4mv6wki5h1ko`) from `PublicAppClientId`
//! at the type level so Contour A OAuth tokens are never mixed with Contour B GQL requests.

use crate::http::{HttpError, HttpsClient, url_encode};
use crate::{TWITCH_GQL_ENDPOINT, TWITCH_USHER_BASE};
use serde::Deserialize;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use twitch_types::{GqlStreamCard, PlaybackAccessToken, PlaybackTokenValue};

/// 1st-party Twitch Web Client-ID (Contour B — anonymous/viewing GQL only, RFD 0002 P2-C1 §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WebGqlClientId(&'static str);

impl WebGqlClientId {
    pub const WEB: Self = Self("kimne78kx3ncx6brgo4mv6wki5h1ko");

    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

/// Validates a Twitch channel login (`1..=25` ASCII alphanumeric or `_`).
pub fn is_valid_channel_login(login: &str) -> bool {
    let len = login.len();
    (1..=25).contains(&len)
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[derive(Debug, Error)]
pub enum TwitchApiError {
    #[error("HTTP error: {0}")]
    Http(#[from] HttpError),
    #[error("channel is offline (HTTP 404)")]
    ChannelOffline,
    #[error("access forbidden (HTTP 403): {0}")]
    Forbidden(String),
    #[error("transient edge error (HTTP {0})")]
    TransientStatus(u16),
    #[error("unexpected HTTP status {status}: {body}")]
    UnexpectedStatus { status: u16, body: String },
    #[error("GQL response missing data: {0}")]
    MissingData(String),
}

const PLAYBACK_ACCESS_TOKEN_QUERY: &str = r#"query PlaybackAccessToken_Template($login: String!, $isLive: Boolean!, $vodID: ID!, $isVod: Boolean!, $playerType: String!, $platform: String!) { streamPlaybackAccessToken(channelName: $login, params: { platform: $platform, playerBackend: "mediaplayer", playerType: $playerType }) @include(if: $isLive) { value signature __typename } videoPlaybackAccessToken(id: $vodID, params: { platform: $platform, playerBackend: "mediaplayer", playerType: $playerType }) @include(if: $isVod) { value signature __typename } }"#;

const TOP_LIVE_STREAMS_QUERY: &str = r#"query RustTwitchTopStreams($first: Int!) { streams(first: $first, options: { sort: VIEWER_COUNT }) { edges { node { id title viewersCount previewImageURL(width: 440, height: 248) broadcaster { id login displayName broadcastSettings { language } } game { name displayName } } } } }"#;

const SEARCH_LIVE_CHANNELS_QUERY: &str = r#"query RustTwitchSearch($query: String!) { searchFor(userQuery: $query, platform: "web") { channels { items { id login displayName stream { id title viewersCount previewImageURL(width: 440, height: 248) game { name displayName } } } } } }"#;

/// High-level anonymous/viewing Twitch GQL + Usher client (Contour B).
#[derive(Clone)]
pub struct TwitchGqlClient {
    http: HttpsClient,
    client_id: WebGqlClientId,
}

impl TwitchGqlClient {
    pub fn new() -> Self {
        Self {
            http: HttpsClient::new(),
            client_id: WebGqlClientId::WEB,
        }
    }

    pub fn with_http(http: HttpsClient) -> Self {
        Self {
            http,
            client_id: WebGqlClientId::WEB,
        }
    }

    fn post_gql(&self, payload: &serde_json::Value) -> Result<serde_json::Value, TwitchApiError> {
        let body = serde_json::to_vec(payload).map_err(HttpError::from)?;
        let resp = self.http.post_json(
            TWITCH_GQL_ENDPOINT,
            &[("Client-Id", self.client_id.as_str())],
            &body,
        )?;
        if resp.status != 200 {
            return Err(TwitchApiError::UnexpectedStatus {
                status: resp.status,
                body: resp.body_text().chars().take(240).collect(),
            });
        }
        let val: serde_json::Value = serde_json::from_slice(&resp.body).map_err(HttpError::from)?;
        if val.get("data").is_none_or(|d| d.is_null())
            && let Some(err_msg) = val.pointer("/errors/0/message").and_then(|v| v.as_str())
        {
            return Err(TwitchApiError::MissingData(format!("GQL error: {err_msg}")));
        }
        Ok(val)
    }

    /// Fetches top live streams globally sorted by viewer count via anonymous GQL.
    pub fn fetch_top_live_streams(
        &self,
        first: usize,
    ) -> Result<Vec<GqlStreamCard>, TwitchApiError> {
        let payload = json!({
            "operationName": "RustTwitchTopStreams",
            "query": TOP_LIVE_STREAMS_QUERY,
            "variables": { "first": first.clamp(1, 30) }
        });
        let val = self.post_gql(&payload)?;
        parse_top_streams_response(&val)
    }

    /// Searches Twitch channels and returns currently live matches.
    pub fn search_live_channels(&self, query: &str) -> Result<Vec<GqlStreamCard>, TwitchApiError> {
        let payload = json!({
            "operationName": "RustTwitchSearch",
            "query": SEARCH_LIVE_CHANNELS_QUERY,
            "variables": { "query": query }
        });
        let val = self.post_gql(&payload)?;
        parse_search_response(&val)
    }

    /// Fetches a live `PlaybackAccessToken` with automatic 1x `site` -> `embed` fallback (RFD 0002 P2-C2 §1.1).
    pub fn fetch_live_playback_token(
        &self,
        channel_login: &str,
    ) -> Result<PlaybackAccessToken, TwitchApiError> {
        let login = channel_login.trim().to_ascii_lowercase();
        if !is_valid_channel_login(&login) {
            return Err(TwitchApiError::Http(HttpError::InvalidUrl(format!(
                "invalid Twitch channel login: {channel_login:?}"
            ))));
        }
        let token = self.fetch_live_token_with_player_type(&login, "site")?;
        if let Ok(parsed) = serde_json::from_str::<PlaybackTokenValue>(&token.value)
            && parsed.authorization.forbidden
        {
            return self.fetch_live_token_with_player_type(&login, "embed");
        }
        Ok(token)
    }

    fn fetch_live_token_with_player_type(
        &self,
        login: &str,
        player_type: &str,
    ) -> Result<PlaybackAccessToken, TwitchApiError> {
        let payload = json!({
            "operationName": "PlaybackAccessToken_Template",
            "query": PLAYBACK_ACCESS_TOKEN_QUERY,
            "variables": {
                "isLive": true,
                "login": login,
                "isVod": false,
                "vodID": "",
                "playerType": player_type,
                "platform": "web"
            }
        });
        let val = self.post_gql(&payload)?;
        let tok_val = val
            .pointer("/data/streamPlaybackAccessToken")
            .ok_or_else(|| TwitchApiError::MissingData("streamPlaybackAccessToken".into()))?;
        if tok_val.is_null() {
            return Err(TwitchApiError::ChannelOffline);
        }
        let token: PlaybackAccessToken =
            serde_json::from_value(tok_val.clone()).map_err(HttpError::from)?;
        Ok(token)
    }

    /// Fetches the Usher Live Master M3U8 playlist, forwarding `token.value` verbatim (URL-encoded).
    pub fn fetch_live_master_m3u8(
        &self,
        channel_login: &str,
        token: &PlaybackAccessToken,
        play_session_id: &str,
    ) -> Result<String, TwitchApiError> {
        let login = channel_login.trim().to_ascii_lowercase();
        if !is_valid_channel_login(&login) {
            return Err(TwitchApiError::Http(HttpError::InvalidUrl(format!(
                "invalid Twitch channel login: {channel_login:?}"
            ))));
        }
        let p = cache_buster_7_digit();
        let url =
            build_usher_live_url_full(&login, &token.value, &token.signature, play_session_id, p);
        let resp = self.http.get(&url, &[])?;
        match resp.status {
            200 => Ok(resp.body_text()),
            404 => Err(TwitchApiError::ChannelOffline),
            403 => Err(TwitchApiError::Forbidden(
                resp.body_text().chars().take(160).collect(),
            )),
            410 | 500..=599 => Err(TwitchApiError::TransientStatus(resp.status)),
            other => Err(TwitchApiError::UnexpectedStatus {
                status: other,
                body: resp.body_text().chars().take(160).collect(),
            }),
        }
    }
}

impl Default for TwitchGqlClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds the full RFD 0002 P2-C2 §1.2 Usher Live URL for LG webOS 3.5 (`supported_codecs=avc1`).
pub fn build_usher_live_url_full(
    channel_login: &str,
    raw_token_value: &str,
    signature: &str,
    play_session_id: &str,
    cache_buster_p: u32,
) -> String {
    let encoded_login = url_encode(channel_login.trim());
    let encoded_token = url_encode(raw_token_value);
    let encoded_sig = url_encode(signature);
    let encoded_sid = url_encode(play_session_id);
    let p = 1_000_000 + (cache_buster_p % 9_000_000);
    format!(
        "{TWITCH_USHER_BASE}/{encoded_login}.m3u8?token={encoded_token}&sig={encoded_sig}&allow_source=true&allow_audio_only=true&fast_bread=true&playlist_include_framerate=true&reassignments_supported=true&supported_codecs=avc1&p={p}&play_session_id={encoded_sid}&transcode_mode=cbr_v1"
    )
}

/// Generates a 32-hex `play_session_id` without extra RNG crates.
pub fn generate_play_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{:032x}",
        nanos ^ 0x9147_FF00_CAFE_BABE_1234_5678_9ABC_DEF0u128
    )
}

fn cache_buster_7_digit() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(1_234_567);
    1_000_000 + (nanos % 9_000_000)
}

#[derive(Deserialize)]
struct GqlGame {
    #[serde(default)]
    name: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
}

#[derive(Deserialize)]
struct GqlBroadcastSettings {
    #[serde(default)]
    language: String,
}

#[derive(Deserialize)]
struct GqlBroadcaster {
    #[serde(default)]
    id: String,
    #[serde(default)]
    login: String,
    #[serde(rename = "displayName", default)]
    display_name: String,
    #[serde(rename = "broadcastSettings")]
    broadcast_settings: Option<GqlBroadcastSettings>,
}

#[derive(Deserialize)]
struct GqlStreamNode {
    #[serde(default)]
    id: String,
    #[serde(default)]
    title: String,
    #[serde(rename = "viewersCount", default)]
    viewers_count: u64,
    #[serde(rename = "previewImageURL", default)]
    preview_image_url: String,
    broadcaster: Option<GqlBroadcaster>,
    game: Option<GqlGame>,
}

pub fn parse_top_streams_response(
    val: &serde_json::Value,
) -> Result<Vec<GqlStreamCard>, TwitchApiError> {
    if let Some(err_msg) = val.pointer("/errors/0/message").and_then(|v| v.as_str())
        && val.pointer("/data/streams/edges").is_none()
    {
        return Err(TwitchApiError::MissingData(format!("GQL error: {err_msg}")));
    }
    let edges = val
        .pointer("/data/streams/edges")
        .and_then(|v| v.as_array())
        .ok_or_else(|| TwitchApiError::MissingData("data.streams.edges".into()))?;

    let mut out = Vec::with_capacity(edges.len());
    for edge in edges {
        let Some(node_val) = edge.get("node") else {
            continue;
        };
        let Ok(node) = serde_json::from_value::<GqlStreamNode>(node_val.clone()) else {
            continue;
        };
        let Some(b) = node.broadcaster else {
            continue;
        };
        if b.login.is_empty() {
            continue;
        }
        let game_name = node
            .game
            .map(|g| {
                if !g.display_name.is_empty() {
                    g.display_name
                } else {
                    g.name
                }
            })
            .unwrap_or_default();
        let language = b.broadcast_settings.map(|s| s.language).unwrap_or_default();
        out.push(GqlStreamCard {
            id: node.id,
            broadcaster_id: b.id,
            broadcaster_login: b.login.clone(),
            broadcaster_name: if b.display_name.is_empty() {
                b.login
            } else {
                b.display_name
            },
            title: node.title,
            game_name,
            viewers_count: node.viewers_count,
            preview_image_url: node.preview_image_url,
            language,
        });
    }
    Ok(out)
}

pub fn parse_search_response(
    val: &serde_json::Value,
) -> Result<Vec<GqlStreamCard>, TwitchApiError> {
    if let Some(err_msg) = val.pointer("/errors/0/message").and_then(|v| v.as_str())
        && val.pointer("/data/searchFor/channels/items").is_none()
    {
        return Err(TwitchApiError::MissingData(format!("GQL error: {err_msg}")));
    }
    let items = val
        .pointer("/data/searchFor/channels/items")
        .and_then(|v| v.as_array())
        .ok_or_else(|| TwitchApiError::MissingData("data.searchFor.channels.items".into()))?;

    let mut out = Vec::new();
    for item in items {
        let Some(stream) = item.get("stream").filter(|s| !s.is_null()) else {
            continue;
        };
        let login = item
            .get("login")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        if login.is_empty() {
            continue;
        }
        let display_name = item
            .get("displayName")
            .and_then(|v| v.as_str())
            .unwrap_or(&login)
            .to_owned();
        let broadcaster_id = item
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let game_name = stream
            .pointer("/game/displayName")
            .or_else(|| stream.pointer("/game/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        out.push(GqlStreamCard {
            id: stream
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),
            broadcaster_id,
            broadcaster_login: login,
            broadcaster_name: display_name,
            title: stream
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),
            game_name,
            viewers_count: stream
                .get("viewersCount")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            preview_image_url: stream
                .get("previewImageURL")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned(),
            language: String::new(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_top_streams_gql_payload() {
        let sample = json!({
            "data": {
                "streams": {
                    "edges": [
                        {
                            "node": {
                                "id": "12345",
                                "title": "Live Rust Stream",
                                "viewersCount": 4200,
                                "previewImageURL": "https://static-cdn.jtvnw.net/previews-ttv/live_user_test-440x248.jpg",
                                "broadcaster": {
                                    "id": "99",
                                    "login": "rustdev",
                                    "displayName": "RustDev",
                                    "broadcastSettings": { "language": "RU" }
                                },
                                "game": { "name": "Software", "displayName": "Software & Game Development" }
                            }
                        }
                    ]
                }
            }
        });
        let cards = parse_top_streams_response(&sample).unwrap();
        assert_eq!(cards.len(), 1);
        assert_eq!(cards[0].broadcaster_login, "rustdev");
        assert_eq!(cards[0].viewers_count, 4200);
        assert_eq!(cards[0].language, "RU");
    }

    #[test]
    fn usher_live_url_preserves_raw_token_and_avc1_only() {
        let url = build_usher_live_url_full(
            "zackrawrr",
            "{\"a\":1}",
            "deadbeef",
            "0123456789abcdef0123456789abcdef",
            42,
        );
        assert!(url.contains("token=%7B%22a%22%3A1%7D"));
        assert!(url.contains("sig=deadbeef"));
        assert!(url.contains("supported_codecs=avc1&"));
        assert!(url.contains("allow_audio_only=true"));
        assert!(url.contains("fast_bread=true"));
    }

    #[test]
    fn prevents_usher_url_injection_and_surfaces_gql_errors() {
        assert!(!is_valid_channel_login("../admin?x=1"));
        assert!(is_valid_channel_login("dota2ti_ru"));
        let injected = build_usher_live_url_full("../evil?a=1", "{}", "s&p=1", "id&x=2", 1);
        assert!(!injected.contains("../evil?a=1"));
        assert!(injected.contains("%2F"));
        assert!(injected.contains("sig=s%26p%3D1"));
        assert!(injected.contains("play_session_id=id%26x%3D2"));

        let err_payload = json!({ "errors": [{ "message": "service unavailable" }] });
        let err = parse_top_streams_response(&err_payload).unwrap_err();
        assert!(err.to_string().contains("service unavailable"));
    }
}

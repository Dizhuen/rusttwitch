//! Twitch GQL (Contour B), Usher HLS (`avc1`), and OAuth 2.0 Device Code Flow (Contour A).
//!
//! Strict Contour Isolation:
//! - Contour B (`WEB_GQL_CLIENT_ID`) is used ONLY for anonymous viewing (TopStreams,
//!   TopGames, CategoryStreams, Channel lookup, and Usher PlaybackAccessToken).
//! - Contour A (user OAuth Client-ID + access token) is used ONLY for OAuth DCF and
//!   authenticated Helix endpoints (`/streams/followed`).

use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{Error, Result};
use crate::http::{url_encode, HttpClient, HttpRequest};
use crate::json::JsonValue;
use crate::models::{AuthTokens, CategoryInfo, ChannelInfo, DeviceCodeInfo, PlaybackInfo, StreamInfo};

pub const WEB_GQL_CLIENT_ID: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";
pub const GQL_ENDPOINT: &str = "https://gql.twitch.tv/gql";
pub const USHER_LIVE_BASE: &str = "https://usher.ttvnw.net/api/channel/hls";
pub const OAUTH_DEVICE_URL: &str = "https://id.twitch.tv/oauth2/device";
pub const OAUTH_TOKEN_URL: &str = "https://id.twitch.tv/oauth2/token";
pub const OAUTH_VALIDATE_URL: &str = "https://id.twitch.tv/oauth2/validate";
pub const TV_OAUTH_CLIENT_ID: &str = "ue6666qo983tsx6so1t0vnawi233wa";
pub const DEFAULT_OAUTH_SCOPES: &str = "user:read:follows chat:read";

/// Validates a Twitch channel login (`1..=25` ASCII alphanumeric or `_`).
pub fn is_valid_channel_login(login: &str) -> bool {
    let len = login.len();
    (1..=25).contains(&len)
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn post_gql(http: &dyn HttpClient, query: &str, variables: JsonValue) -> Result<JsonValue> {
    let body = JsonValue::object(vec![
        ("query", JsonValue::String(query.to_string())),
        ("variables", variables),
    ])
    .to_json_string();

    let req = HttpRequest::post_json(GQL_ENDPOINT, body)
        .with_header("Client-Id", WEB_GQL_CLIENT_ID)
        .with_header("Accept", "application/json")
        .with_timeout_ms(10_000);

    let resp = http.execute(&req)?;
    if resp.status != 200 {
        return Err(Error::Network(format!("Twitch GQL HTTP {}", resp.status)));
    }
    let text = resp.text()?;
    JsonValue::parse(&text)
}

fn parse_stream_node(node: &JsonValue) -> Option<StreamInfo> {
    let bc = node.get("broadcaster")?;
    let login = bc.get("login").and_then(|v| v.as_str())?.to_string();
    if login.is_empty() {
        return None;
    }
    let display_name = bc
        .get("displayName")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&login)
        .to_string();
    let broadcaster_id = bc
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let avatar_url = bc
        .get("profileImageURL")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let language = bc
        .path(&["broadcastSettings", "language"])
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let category_name = node
        .path(&["game", "displayName"])
        .or_else(|| node.path(&["game", "name"]))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Some(StreamInfo {
        id: node.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        broadcaster_id,
        login,
        display_name,
        title: node.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        category_name,
        viewers: node.get("viewersCount").and_then(|v| v.as_u64()).unwrap_or(0),
        language,
        preview_url: node
            .get("previewImageURL")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        avatar_url,
        created_at: node
            .get("createdAt")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// Fetches top live streams sorted by viewer count.
pub fn fetch_top_streams(http: &dyn HttpClient, first: usize) -> Result<Vec<StreamInfo>> {
    const Q: &str = r#"query RustTwitchTopStreams($first: Int!) {
  streams(first: $first, options: { sort: VIEWER_COUNT }) {
    edges {
      node {
        id title viewersCount createdAt
        previewImageURL(width: 440, height: 248)
        broadcaster { id login displayName profileImageURL(width: 70) broadcastSettings { language } }
        game { id name displayName }
      }
    }
  }
}"#;
    let vars = JsonValue::object(vec![("first", JsonValue::Number(first.clamp(1, 50) as f64))]);
    let root = post_gql(http, Q, vars)?;
    let mut out = Vec::new();
    if let Some(edges) = root.path(&["data", "streams", "edges"]).and_then(|v| v.as_array()) {
        for edge in edges {
            if let Some(node) = edge.get("node") {
                if let Some(s) = parse_stream_node(node) {
                    out.push(s);
                }
            }
        }
    }
    Ok(out)
}

/// Fetches top Twitch categories / games.
pub fn fetch_top_games(http: &dyn HttpClient, first: usize) -> Result<Vec<CategoryInfo>> {
    const Q: &str = r#"query RustTwitchTopGames($first: Int!) {
  games(first: $first) {
    edges {
      node {
        id name displayName viewersCount
        boxArtURL(width: 285, height: 380)
      }
    }
  }
}"#;
    let vars = JsonValue::object(vec![("first", JsonValue::Number(first.clamp(1, 50) as f64))]);
    let root = post_gql(http, Q, vars)?;
    let mut out = Vec::new();
    if let Some(edges) = root.path(&["data", "games", "edges"]).and_then(|v| v.as_array()) {
        for edge in edges {
            if let Some(n) = edge.get("node") {
                let name = match n.get("name").and_then(|v| v.as_str()) {
                    Some(s) if !s.is_empty() => s.to_string(),
                    _ => continue,
                };
                let display_name = n
                    .get("displayName")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&name)
                    .to_string();
                out.push(CategoryInfo {
                    id: n.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    name,
                    display_name,
                    viewers: n.get("viewersCount").and_then(|v| v.as_u64()).unwrap_or(0),
                    box_art_url: n
                        .get("boxArtURL")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                });
            }
        }
    }
    Ok(out)
}

/// Fetches live streams in a specific game/category.
pub fn fetch_category_streams(
    http: &dyn HttpClient,
    game_name: &str,
    first: usize,
) -> Result<Vec<StreamInfo>> {
    const Q: &str = r#"query RustTwitchCategoryStreams($name: String!, $first: Int!) {
  game(name: $name) {
    name displayName
    streams(first: $first, options: { sort: VIEWER_COUNT }) {
      edges {
        node {
          id title viewersCount createdAt
          previewImageURL(width: 440, height: 248)
          broadcaster { id login displayName profileImageURL(width: 70) broadcastSettings { language } }
          game { id name displayName }
        }
      }
    }
  }
}"#;
    let vars = JsonValue::object(vec![
        ("name", JsonValue::String(game_name.to_string())),
        ("first", JsonValue::Number(first.clamp(1, 50) as f64)),
    ]);
    let root = post_gql(http, Q, vars)?;
    let mut out = Vec::new();
    if let Some(edges) = root
        .path(&["data", "game", "streams", "edges"])
        .and_then(|v| v.as_array())
    {
        for edge in edges {
            if let Some(node) = edge.get("node") {
                if let Some(s) = parse_stream_node(node) {
                    out.push(s);
                }
            }
        }
    }
    Ok(out)
}

/// Direct channel lookup via `user(login)` (works without integrity token).
pub fn fetch_channel_info(http: &dyn HttpClient, login: &str) -> Result<Option<ChannelInfo>> {
    let clean = login.trim().to_ascii_lowercase();
    if !is_valid_channel_login(&clean) {
        return Ok(None);
    }
    const Q: &str = r#"query RustTwitchChannel($login: String!) {
  user(login: $login) {
    id login displayName description
    profileImageURL(width: 70)
    followers { totalCount }
    stream {
      id title viewersCount createdAt
      previewImageURL(width: 440, height: 248)
      game { id name displayName }
    }
  }
}"#;
    let vars = JsonValue::object(vec![("login", JsonValue::String(clean))]);
    let root = post_gql(http, Q, vars)?;
    let user = match root.path(&["data", "user"]) {
        Some(u) if u.as_object().is_some() => u,
        _ => return Ok(None),
    };
    let u_login = match user.get("login").and_then(|v| v.as_str()) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => return Ok(None),
    };
    let display_name = user
        .get("displayName")
        .and_then(|v| v.as_str())
        .unwrap_or(&u_login)
        .to_string();
    let uid = user.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let avatar_url = user
        .get("profileImageURL")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let live_stream = user.get("stream").and_then(|st| {
        st.as_object()?;
        Some(StreamInfo {
            id: st.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            broadcaster_id: uid.clone(),
            login: u_login.clone(),
            display_name: display_name.clone(),
            title: st.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            category_name: st
                .path(&["game", "displayName"])
                .or_else(|| st.path(&["game", "name"]))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            viewers: st.get("viewersCount").and_then(|v| v.as_u64()).unwrap_or(0),
            language: String::new(),
            preview_url: st
                .get("previewImageURL")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            avatar_url: avatar_url.clone(),
            created_at: st
                .get("createdAt")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        })
    });

    Ok(Some(ChannelInfo {
        id: uid,
        login: u_login,
        display_name,
        description: user
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        avatar_url,
        followers: user
            .path(&["followers", "totalCount"])
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        live_stream,
    }))
}

/// Anonymous Twitch GQL `searchSuggestions` query — finds live channels by partial name.
fn fetch_search_suggestions_live(http: &dyn HttpClient, query: &str) -> Result<Vec<StreamInfo>> {
    const Q: &str = r#"query RustTwitchSearchSuggestions($q: String!) {
  searchSuggestions(queryFragment: $q) {
    edges {
      node {
        text
        content {
          __typename
          ... on SearchSuggestionChannel {
            id
            login
            user {
              id
              login
              displayName
              profileImageURL(width: 70)
              stream {
                id
                title
                viewersCount
                createdAt
                previewImageURL(width: 440, height: 248)
                game { id name displayName }
              }
            }
          }
        }
      }
    }
  }
}"#;
    let vars = JsonValue::object(vec![("q", JsonValue::String(query.to_string()))]);
    let root = post_gql(http, Q, vars)?;
    let mut out = Vec::new();
    if let Some(edges) = root
        .path(&["data", "searchSuggestions", "edges"])
        .and_then(|v| v.as_array())
    {
        for edge in edges {
            let user = match edge.path(&["node", "content", "user"]) {
                Some(u) if u.as_object().is_some() => u,
                _ => continue,
            };
            let st = match user.get("stream") {
                Some(st) if st.as_object().is_some() => st,
                _ => continue,
            };
            let login = match user.get("login").and_then(|v| v.as_str()) {
                Some(l) if !l.is_empty() => l.to_string(),
                _ => continue,
            };
            let display_name = user
                .get("displayName")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&login)
                .to_string();
            out.push(StreamInfo {
                id: st.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                broadcaster_id: user.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                login,
                display_name,
                title: st.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                category_name: st
                    .path(&["game", "displayName"])
                    .or_else(|| st.path(&["game", "name"]))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                viewers: st.get("viewersCount").and_then(|v| v.as_u64()).unwrap_or(0),
                language: String::new(),
                preview_url: st
                    .get("previewImageURL")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                avatar_url: user
                    .get("profileImageURL")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                created_at: st
                    .get("createdAt")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    Ok(out)
}

/// Searches channels/streams via Twitch GQL searchSuggestions, exact channel login,, category lookup, and
/// case-insensitive filtering over cached live streams.
pub fn search_live_streams(
    http: &dyn HttpClient,
    query: &str,
    cached_streams: &[StreamInfo],
) -> Result<Vec<StreamInfo>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut results: Vec<StreamInfo> = Vec::new();
    let mut push_unique = |s: StreamInfo| {
        if !results
            .iter()
            .any(|e| e.login.eq_ignore_ascii_case(&s.login))
        {
            results.push(s);
        }
    };

    // 0. Twitch GQL searchSuggestions (partial channel name -> live stream results).
    if let Ok(suggested) = fetch_search_suggestions_live(http, q) {
        for s in suggested {
            push_unique(s);
        }
    }

    // 1. Direct exact channel lookup (works even when searchFor requires integrity).
    let login_candidate = q.replace(' ', "");
    if is_valid_channel_login(&login_candidate) {
        if let Ok(Some(ch)) = fetch_channel_info(http, &login_candidate) {
            if let Some(st) = ch.live_stream {
                push_unique(st);
            }
        }
    }

    // 2. Category exact match lookup.
    if let Ok(cat_streams) = fetch_category_streams(http, q, 12) {
        for s in cat_streams {
            push_unique(s);
        }
    }

    // 3. Fuzzy match over cached top streams.
    let q_lower = q.to_lowercase();
    for s in cached_streams {
        if s.login.to_lowercase().contains(&q_lower)
            || s.display_name.to_lowercase().contains(&q_lower)
            || s.title.to_lowercase().contains(&q_lower)
            || s.category_name.to_lowercase().contains(&q_lower)
        {
            push_unique(s.clone());
        }
    }

    Ok(results)
}

/// Fetches Usher live HLS `PlaybackAccessToken` (`site` with automatic `embed` fallback).
pub fn fetch_playback_access_token(http: &dyn HttpClient, login: &str) -> Result<PlaybackInfo> {
    let clean = login.trim().to_ascii_lowercase();
    if !is_valid_channel_login(&clean) {
        return Err(Error::Api(format!("invalid channel login: {login}")));
    }

    // Prefer `embed` (Streamlink default: avoids/minimizes web pre-roll stitched ads while
    // keeping H.264), then `frontpage`, falling back to `site`.
    let (val, sig, used_embed) = match request_pat(http, &clean, "embed") {
        Ok((v, s, false)) => (v, s, true),
        _ => match request_pat(http, &clean, "frontpage") {
            Ok((v, s, false)) => (v, s, true),
            _ => {
                let (v, s, _) = request_pat(http, &clean, "site")?;
                (v, s, false)
            }
        },
    };

    let master_playlist_url = build_usher_live_url(&clean, &val, &sig);
    Ok(PlaybackInfo {
        login: clean,
        token_value: val,
        signature: sig,
        master_playlist_url,
        used_embed_fallback: used_embed,
    })
}

fn request_pat(
    http: &dyn HttpClient,
    login: &str,
    player_type: &str,
) -> Result<(String, String, bool)> {
    const Q: &str = r#"query PlaybackAccessToken_Live($login: String!, $playerType: String!, $platform: String!) {
  streamPlaybackAccessToken(channelName: $login, params: {platform: $platform, playerBackend: "mediaplayer", playerType: $playerType}) {
    value
    signature
    authorization { isForbidden forbiddenReasonCode }
  }
}"#;
    let vars = JsonValue::object(vec![
        ("login", JsonValue::String(login.to_string())),
        ("playerType", JsonValue::String(player_type.to_string())),
        ("platform", JsonValue::String("web".to_string())),
    ]);
    let root = post_gql(http, Q, vars)?;
    let tok = root
        .path(&["data", "streamPlaybackAccessToken"])
        .ok_or_else(|| Error::Api("missing streamPlaybackAccessToken".to_string()))?;
    let value = tok
        .get("value")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Api("empty playback token value".to_string()))?
        .to_string();
    let signature = tok
        .get("signature")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Api("empty playback token signature".to_string()))?
        .to_string();
    let forbidden = tok
        .path(&["authorization", "isForbidden"])
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    Ok((value, signature, forbidden))
}

/// Builds the Usher live HLS master playlist URL requesting H.264 (`avc1`) for LG webOS 3.5.
pub fn build_usher_live_url(login: &str, token_value: &str, signature: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1_234_567);
    let p = (nanos % 9_000_000) + 1_000_000;
    let session = format!("{:032x}", nanos.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    format!(
        "{USHER_LIVE_BASE}/{}.m3u8?token={}&sig={}&allow_source=true&allow_audio_only=true&playlist_include_framerate=true&reassignments_supported=true&p={}&play_session_id={}",
        url_encode(login),
        url_encode(token_value),
        url_encode(signature),
        p,
        &session[..32]
    )
}

/// Contour A: starts Twitch OAuth 2.0 Device Code Flow.
pub fn start_device_code_flow(http: &dyn HttpClient, client_id: &str) -> Result<DeviceCodeInfo> {
    if client_id.trim().is_empty() {
        return Err(Error::Api(
            "Twitch OAuth client_id is empty".to_string(),
        ));
    }
    let body = format!(
        "client_id={}&scopes={}",
        url_encode(client_id.trim()),
        url_encode(DEFAULT_OAUTH_SCOPES)
    );
    let req = HttpRequest::post_form(OAUTH_DEVICE_URL, body).with_timeout_ms(10_000);
    let resp = http.execute(&req)?;
    if resp.status != 200 {
        return Err(Error::Network(format!("OAuth device HTTP {}", resp.status)));
    }
    let v = JsonValue::parse(&resp.text()?)?;
    Ok(DeviceCodeInfo {
        device_code: v
            .get("device_code")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        user_code: v
            .get("user_code")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        verification_uri: v
            .get("verification_uri")
            .and_then(|x| x.as_str())
            .unwrap_or("https://www.twitch.tv/activate")
            .to_string(),
        expires_in: v.get("expires_in").and_then(|x| x.as_u64()).unwrap_or(1800),
        interval: v.get("interval").and_then(|x| x.as_u64()).unwrap_or(5),
    })
}

/// Result of one Device Code Flow token poll.
#[derive(Debug, Clone)]
pub enum DevicePollResult {
    Pending,
    SlowDown,
    Expired,
    Authorized(AuthTokens),
}

/// Contour A: polls `https://id.twitch.tv/oauth2/token` for Device Code Flow completion.
pub fn poll_device_code_token(
    http: &dyn HttpClient,
    client_id: &str,
    device_code: &str,
) -> Result<DevicePollResult> {
    let cid = if client_id.trim().is_empty() {
        TV_OAUTH_CLIENT_ID
    } else {
        client_id.trim()
    };
    let body = format!(
        "client_id={}&scopes={}&device_code={}&grant_type={}",
        url_encode(cid),
        url_encode(DEFAULT_OAUTH_SCOPES),
        url_encode(device_code),
        url_encode("urn:ietf:params:oauth:grant-type:device_code")
    );
    let req = HttpRequest::post_form(OAUTH_TOKEN_URL, body).with_timeout_ms(10_000);
    let resp = http.execute(&req)?;
    let text = resp.text().unwrap_or_default();
    let v = JsonValue::parse(&text).unwrap_or(JsonValue::Null);
    if resp.status == 200 {
        let access_token = v
            .get("access_token")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        if access_token.is_empty() {
            return Ok(DevicePollResult::Pending);
        }
        let refresh_token = v
            .get("refresh_token")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let (user_id, user_login) = validate_oauth_token(http, &access_token)
            .unwrap_or_else(|_| (String::new(), String::new()));
        return Ok(DevicePollResult::Authorized(AuthTokens {
            access_token,
            refresh_token,
            user_id,
            user_login,
        }));
    }
    let msg = v
        .get("message")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_lowercase();
    if msg.contains("authorization_pending") {
        Ok(DevicePollResult::Pending)
    } else if msg.contains("slow_down") {
        Ok(DevicePollResult::SlowDown)
    } else if msg.contains("expired") || msg.contains("invalid device code") {
        Ok(DevicePollResult::Expired)
    } else {
        Ok(DevicePollResult::Pending)
    }
}

/// Validates an OAuth access token and returns `(user_id, login)`.
pub fn validate_oauth_token(http: &dyn HttpClient, access_token: &str) -> Result<(String, String)> {
    let req = HttpRequest::get(OAUTH_VALIDATE_URL)
        .with_header("Authorization", format!("OAuth {}", access_token))
        .with_timeout_ms(8_000);
    let resp = http.execute(&req)?;
    if resp.status != 200 {
        return Err(Error::Network(format!("OAuth validate HTTP {}", resp.status)));
    }
    let v = JsonValue::parse(&resp.text()?)?;
    let uid = v
        .get("user_id")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let login = v
        .get("login")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    Ok((uid, login))
}

/// Refreshes an expired Twitch OAuth token using `refresh_token`.
pub fn refresh_oauth_token(
    http: &dyn HttpClient,
    client_id: &str,
    auth: &AuthTokens,
) -> Result<AuthTokens> {
    if auth.refresh_token.is_empty() {
        return Err(Error::Api("no refresh_token".into()));
    }
    let cid = if client_id.trim().is_empty() {
        TV_OAUTH_CLIENT_ID
    } else {
        client_id.trim()
    };
    let body = format!(
        "client_id={}&grant_type=refresh_token&refresh_token={}",
        url_encode(cid),
        url_encode(&auth.refresh_token)
    );
    let req = HttpRequest::post_form(OAUTH_TOKEN_URL, body).with_timeout_ms(10_000);
    let resp = http.execute(&req)?;
    if resp.status != 200 {
        return Err(Error::Network(format!("OAuth refresh HTTP {}", resp.status)));
    }
    let v = JsonValue::parse(&resp.text()?)?;
    let access_token = v
        .get("access_token")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    if access_token.is_empty() {
        return Err(Error::Api("empty refreshed access_token".into()));
    }
    let refresh_token = v
        .get("refresh_token")
        .and_then(|x| x.as_str())
        .unwrap_or(&auth.refresh_token)
        .to_string();
    let (uid, login) = validate_oauth_token(http, &access_token)
        .unwrap_or_else(|_| (auth.user_id.clone(), auth.user_login.clone()));
    Ok(AuthTokens {
        access_token,
        refresh_token,
        user_id: uid,
        user_login: login,
    })
}

/// Contour A: fetches live followed streams via Twitch GQL `currentUser.followedLiveUsers`
/// (works natively with TV OAuth Device Code Flow tokens), with Helix fallback.
pub fn fetch_followed_streams(
    http: &dyn HttpClient,
    client_id: &str,
    auth: &AuthTokens,
) -> Result<Vec<StreamInfo>> {
    if !auth.is_signed_in() {
        return Ok(Vec::new());
    }
    let cid = if client_id.trim().is_empty() {
        TV_OAUTH_CLIENT_ID
    } else {
        client_id.trim()
    };

    // Primary: Twitch GQL currentUser.followedLiveUsers (returns preview + avatar + game + viewers)
    let gql_query = r#"query {
  currentUser {
    id
    login
    displayName
    followedLiveUsers(first: 30) {
      edges {
        node {
          id
          login
          displayName
          profileImageURL(width: 70)
          stream {
            id
            title
            viewersCount
            createdAt
            previewImageURL(width: 440, height: 248)
            game { id name displayName }
          }
        }
      }
    }
  }
}"#;
    let mut map = std::collections::BTreeMap::new();
    map.insert("query".to_string(), JsonValue::String(gql_query.to_string()));
    let payload = JsonValue::Object(map).to_json_string();
    let gql_req = HttpRequest::post_json(GQL_ENDPOINT, payload)
        .with_header("Client-Id", cid)
        .with_header("Authorization", format!("OAuth {}", auth.access_token))
        .with_timeout_ms(10_000);
    if let Ok(resp) = http.execute(&gql_req) {
        if resp.status == 200 {
            if let Ok(root) = JsonValue::parse(&resp.text().unwrap_or_default()) {
                if let Some(edges) = root
                    .path(&["data", "currentUser", "followedLiveUsers", "edges"])
                    .and_then(|v| v.as_array())
                {
                    let mut out = Vec::new();
                    for edge in edges {
                        let Some(node) = edge.get("node") else { continue };
                        let Some(st) = node.get("stream") else { continue };
                        if matches!(st, JsonValue::Null) {
                            continue;
                        }
                        let login = match node.get("login").and_then(|v| v.as_str()) {
                            Some(s) if !s.is_empty() => s.to_string(),
                            _ => continue,
                        };
                        let display_name = node
                            .get("displayName")
                            .and_then(|v| v.as_str())
                            .unwrap_or(&login)
                            .to_string();
                        let cat = st
                            .path(&["game", "displayName"])
                            .or_else(|| st.path(&["game", "name"]))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        out.push(StreamInfo {
                            id: st.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            broadcaster_id: node.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            login,
                            display_name,
                            title: st.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                            category_name: cat,
                            viewers: st.get("viewersCount").and_then(|v| v.as_u64()).unwrap_or(0),
                            language: String::new(),
                            preview_url: st
                                .get("previewImageURL")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            avatar_url: node
                                .get("profileImageURL")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                            created_at: st
                                .get("createdAt")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                        });
                    }
                    return Ok(out);
                }
            }
        }
    }

    // Fallback: Twitch Helix /streams/followed
    fetch_followed_streams_helix(http, cid, auth)
}

fn fetch_followed_streams_helix(
    http: &dyn HttpClient,
    client_id: &str,
    auth: &AuthTokens,
) -> Result<Vec<StreamInfo>> {
    if !auth.is_signed_in() || auth.user_id.is_empty() || client_id.trim().is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://api.twitch.tv/helix/streams/followed?user_id={}&first=24",
        url_encode(&auth.user_id)
    );
    let req = HttpRequest::get(url)
        .with_header("Client-Id", client_id.trim())
        .with_header("Authorization", format!("Bearer {}", auth.access_token))
        .with_timeout_ms(10_000);
    let resp = http.execute(&req)?;
    if resp.status != 200 {
        return Err(Error::Network(format!("Helix followed HTTP {}", resp.status)));
    }
    let root = JsonValue::parse(&resp.text()?)?;
    let mut out = Vec::new();
    if let Some(items) = root.get("data").and_then(|v| v.as_array()) {
        for n in items {
            let login = match n.get("user_login").and_then(|v| v.as_str()) {
                Some(s) if !s.is_empty() => s.to_string(),
                _ => continue,
            };
            let thumb = n
                .get("thumbnail_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .replace("{width}", "440")
                .replace("{height}", "248");
            out.push(StreamInfo {
                id: n.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                broadcaster_id: n
                    .get("user_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                login: login.clone(),
                display_name: n
                    .get("user_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(&login)
                    .to_string(),
                title: n.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                category_name: n
                    .get("game_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                viewers: n.get("viewer_count").and_then(|v| v.as_u64()).unwrap_or(0),
                language: n
                    .get("language")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                preview_url: thumb,
                avatar_url: String::new(),
                created_at: n
                    .get("started_at")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_logins_and_builds_usher_url() {
        assert!(is_valid_channel_login("illojuan"));
        assert!(is_valid_channel_login("user_123"));
        assert!(!is_valid_channel_login(""));
        assert!(!is_valid_channel_login("bad/login"));
        let url = build_usher_live_url("illojuan", "{\"ch\":\"a\"}", "deadbeef");
        assert!(url.starts_with("https://usher.ttvnw.net/api/channel/hls/illojuan.m3u8?"));
        assert!(url.contains("allow_source=true"));
        assert!(url.contains("sig=deadbeef"));
    }
}

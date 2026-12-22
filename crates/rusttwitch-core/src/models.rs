//! Core domain models for RustTwitch.

/// A live Twitch stream card displayed in Home, Browse, Following, or Search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamInfo {
    pub id: String,
    pub broadcaster_id: String,
    pub login: String,
    pub display_name: String,
    pub title: String,
    pub category_name: String,
    pub viewers: u64,
    pub language: String,
    pub preview_url: String,
    pub avatar_url: String,
    pub created_at: String,
}

/// A Twitch game/category item in Browse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CategoryInfo {
    pub id: String,
    pub name: String,
    pub display_name: String,
    pub viewers: u64,
    pub box_art_url: String,
}

/// Detailed channel metadata (online or offline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelInfo {
    pub id: String,
    pub login: String,
    pub display_name: String,
    pub description: String,
    pub avatar_url: String,
    pub followers: u64,
    pub live_stream: Option<StreamInfo>,
}

/// Playback access token + master HLS playlist URL from Twitch Usher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackInfo {
    pub login: String,
    pub token_value: String,
    pub signature: String,
    pub master_playlist_url: String,
    pub used_embed_fallback: bool,
}

/// Twitch chat badges attached to a user message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatBadge {
    Broadcaster,
    Moderator,
    Vip,
    Subscriber,
    Partner,
    Premium,
    Turbo,
    Staff,
}

/// A single parsed Twitch IRCv3 chat message.
/// Inline run inside a rendered chat message (text or emote image).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatSpan {
    Text(String),
    Emote { name: String, url: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub id: String,
    pub author: String,
    pub color_rgb: [u8; 3],
    pub text: String,
    pub badges: Vec<ChatBadge>,
    pub is_action: bool,
    pub is_system: bool,
    pub spans: Vec<ChatSpan>,
}

/// A 7TV v3 emote definition (global or channel set).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmoteDef {
    pub id: String,
    pub name: String,
    pub url_1x: String,
    pub url_2x: String,
    pub zero_width: bool,
    pub animated: bool,
}

/// OAuth 2.0 Device Code Flow initiation response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceCodeInfo {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// Authenticated Contour A OAuth tokens.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuthTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: String,
    pub user_login: String,
}

impl AuthTokens {
    pub fn is_signed_in(&self) -> bool {
        !self.access_token.is_empty()
    }
}

/// Formats viewer count compactly (e.g., `36.4K`, `1.2M`, `842`).
pub fn format_viewers(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_viewer_counts() {
        assert_eq!(format_viewers(0), "0");
        assert_eq!(format_viewers(842), "842");
        assert_eq!(format_viewers(36_473), "36.5K");
        assert_eq!(format_viewers(1_250_000), "1.2M");
    }
}

//! Persistent application configuration for RustTwitch.

use std::fs;
use std::path::{Path, PathBuf};

use crate::i18n::Language;
use crate::json::JsonValue;
use crate::models::AuthTokens;

/// How the live chat panel interacts with the video plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatMode {
    /// Video shrinks/shifts to the left in exact 16:9 so chat never covers the stream.
    SideBySide,
    /// Video stays 100% fullscreen and chat overlays on the right with transparency.
    Overlay,
}

impl ChatMode {
    pub fn toggle(self) -> Self {
        match self {
            ChatMode::SideBySide => ChatMode::Overlay,
            ChatMode::Overlay => ChatMode::SideBySide,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            ChatMode::SideBySide => "side_by_side",
            ChatMode::Overlay => "overlay",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub language: Language,
    pub chat_visible: bool,
    pub chat_mode: ChatMode,
    pub chat_opacity_pct: u8,
    pub chat_font_scale_pct: u8,
    pub seventv_enabled: bool,
    pub low_latency: bool,
    pub prefer_60fps: bool,
    pub preferred_quality: String,
    pub texture_cache_mb: usize,
    pub animations_enabled: bool,
    pub oauth_client_id: String,
    pub auth: AuthTokens,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::Ru,
            chat_visible: true,
            chat_mode: ChatMode::SideBySide,
            chat_opacity_pct: 85,
            chat_font_scale_pct: 100,
            seventv_enabled: true,
            low_latency: false,
            prefer_60fps: true,
            preferred_quality: "auto".to_string(),
            texture_cache_mb: 24,
            animations_enabled: true,
            oauth_client_id: crate::twitch::TV_OAUTH_CLIENT_ID.to_string(),
            auth: AuthTokens::default(),
        }
    }
}

impl AppConfig {
    pub fn default_dir() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("rusttwitch");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".config").join("rusttwitch");
            }
        }
        PathBuf::from("/tmp/rusttwitch")
    }

    pub fn load_from(dir: &Path) -> Self {
        let path = dir.join("config.json");
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(_) => return Self::default(),
        };
        let v = match JsonValue::parse(&text) {
            Ok(v) => v,
            Err(_) => return Self::default(),
        };
        let mut cfg = Self::default();
        if let Some(lang) = v.get("language").and_then(|x| x.as_str()) {
            cfg.language = if lang.eq_ignore_ascii_case("en") {
                Language::En
            } else {
                Language::Ru
            };
        }
        if let Some(b) = v.get("chat_visible").and_then(|x| x.as_bool()) {
            cfg.chat_visible = b;
        }
        if let Some(m) = v.get("chat_mode").and_then(|x| x.as_str()) {
            cfg.chat_mode = if m.eq_ignore_ascii_case("overlay") {
                ChatMode::Overlay
            } else {
                ChatMode::SideBySide
            };
        }
        if let Some(n) = v.get("chat_opacity_pct").and_then(|x| x.as_u64()) {
            cfg.chat_opacity_pct = (n as u8).clamp(30, 100);
        }
        if let Some(n) = v.get("chat_font_scale_pct").and_then(|x| x.as_u64()) {
            cfg.chat_font_scale_pct = (n as u8).clamp(80, 140);
        }
        if let Some(b) = v.get("seventv_enabled").and_then(|x| x.as_bool()) {
            cfg.seventv_enabled = b;
        }
        if let Some(b) = v.get("low_latency").and_then(|x| x.as_bool()) {
            cfg.low_latency = b;
        }
        if let Some(b) = v.get("prefer_60fps").and_then(|x| x.as_bool()) {
            cfg.prefer_60fps = b;
        }
        if let Some(s) = v.get("preferred_quality").and_then(|x| x.as_str()) {
            if !s.is_empty() {
                cfg.preferred_quality = s.to_string();
            }
        }
        if let Some(n) = v.get("texture_cache_mb").and_then(|x| x.as_u64()) {
            cfg.texture_cache_mb = (n as usize).clamp(8, 64);
        }
        if let Some(b) = v.get("animations_enabled").and_then(|x| x.as_bool()) {
            cfg.animations_enabled = b;
        }
        if let Some(s) = v.get("oauth_client_id").and_then(|x| x.as_str()) {
            if !s.trim().is_empty() {
                cfg.oauth_client_id = s.to_string();
            }
        }
        if let Some(s) = v.get("auth_access_token").and_then(|x| x.as_str()) {
            cfg.auth.access_token = s.to_string();
        }
        if let Some(s) = v.get("auth_refresh_token").and_then(|x| x.as_str()) {
            cfg.auth.refresh_token = s.to_string();
        }
        if let Some(s) = v.get("auth_user_id").and_then(|x| x.as_str()) {
            cfg.auth.user_id = s.to_string();
        }
        if let Some(s) = v.get("auth_user_login").and_then(|x| x.as_str()) {
            cfg.auth.user_login = s.to_string();
        }
        cfg
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let obj = JsonValue::object(vec![
            ("language", JsonValue::String(self.language.code().to_string())),
            ("chat_visible", JsonValue::Bool(self.chat_visible)),
            ("chat_mode", JsonValue::String(self.chat_mode.code().to_string())),
            ("chat_opacity_pct", JsonValue::Number(self.chat_opacity_pct as f64)),
            ("chat_font_scale_pct", JsonValue::Number(self.chat_font_scale_pct as f64)),
            ("seventv_enabled", JsonValue::Bool(self.seventv_enabled)),
            ("low_latency", JsonValue::Bool(self.low_latency)),
            ("prefer_60fps", JsonValue::Bool(self.prefer_60fps)),
            ("preferred_quality", JsonValue::String(self.preferred_quality.clone())),
            ("texture_cache_mb", JsonValue::Number(self.texture_cache_mb as f64)),
            ("animations_enabled", JsonValue::Bool(self.animations_enabled)),
            ("oauth_client_id", JsonValue::String(self.oauth_client_id.clone())),
            ("auth_access_token", JsonValue::String(self.auth.access_token.clone())),
            ("auth_refresh_token", JsonValue::String(self.auth.refresh_token.clone())),
            ("auth_user_id", JsonValue::String(self.auth.user_id.clone())),
            ("auth_user_login", JsonValue::String(self.auth.user_login.clone())),
        ]);
        let tmp = dir.join("config.json.tmp");
        let dst = dir.join("config.json");
        fs::write(&tmp, obj.to_json_string())?;
        fs::rename(tmp, dst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let dir = std::env::temp_dir().join("rusttwitch_cfg_test");
        let _ = fs::remove_dir_all(&dir);
        let cfg = AppConfig {
            language: Language::En,
            chat_mode: ChatMode::Overlay,
            chat_opacity_pct: 65,
            chat_font_scale_pct: 120,
            seventv_enabled: false,
            low_latency: false,
            preferred_quality: "720p60".to_string(),
            ..AppConfig::default()
        };
        cfg.save_to(&dir).expect("save");
        let loaded = AppConfig::load_from(&dir);
        assert_eq!(loaded.language, Language::En);
        assert_eq!(loaded.chat_mode, ChatMode::Overlay);
        assert_eq!(loaded.chat_opacity_pct, 65);
        assert_eq!(loaded.chat_font_scale_pct, 120);
        assert!(!loaded.seventv_enabled);
        assert!(!loaded.low_latency);
        assert_eq!(loaded.preferred_quality, "720p60");
        let _ = fs::remove_dir_all(&dir);
    }
}

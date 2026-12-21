pub mod logger;

use bitflags::bitflags;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::watch;
use twitch_types::{
    ChannelLogin, SerializedSettingEntry, SerializedSettings, SevenTvConfigV1, WireChatMessage,
    WireEmoteV3,
};

/// Returns a writable persistent directory for config, logs, and cache on LG webOS 3.5 and Linux.
pub fn persistent_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        let p = PathBuf::from(xdg).join("rusttwitch");
        if std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        let p = PathBuf::from(home).join(".config").join("rusttwitch");
        if std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    let webos_fallback = PathBuf::from("/media/developer/temp/webosbrew/org.rusttwitch.app");
    if Path::new("/media/developer").exists() && std::fs::create_dir_all(&webos_fallback).is_ok() {
        return webos_fallback;
    }
    let tmp = std::env::temp_dir().join("rusttwitch");
    let _ = std::fs::create_dir_all(&tmp);
    tmp
}

/// Fan-in cooperative cancellation handle (Oxide RFD 400).
#[derive(Clone)]
pub struct CoopCancel {
    tx: Arc<watch::Sender<bool>>,
    rx: watch::Receiver<bool>,
}

impl CoopCancel {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self {
            tx: Arc::new(tx),
            rx,
        }
    }

    pub fn trigger(&self) {
        let _ = self.tx.send(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.rx.borrow()
    }

    pub async fn wait(&mut self) {
        if !*self.rx.borrow() {
            let _ = self.rx.changed().await;
        }
    }
}

impl Default for CoopCancel {
    fn default() -> Self {
        Self::new()
    }
}

/// Byte-bounded LRU cache for RAM/VRAM pools (RFD 0001 C5.3).
pub struct ByteBoundedLru<K, V> {
    max_bytes: usize,
    used_bytes: usize,
    entries: IndexMap<K, (V, usize)>,
}

impl<K: Eq + Hash, V> ByteBoundedLru<K, V> {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            used_bytes: 0,
            entries: IndexMap::new(),
        }
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn insert(&mut self, key: K, value: V, byte_size: usize) {
        if let Some((_, old_sz)) = self.entries.shift_remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(old_sz);
        }
        while self.used_bytes + byte_size > self.max_bytes && !self.entries.is_empty() {
            if let Some((_, (_, evicted_sz))) = self.entries.shift_remove_index(0) {
                self.used_bytes = self.used_bytes.saturating_sub(evicted_sz);
            }
        }
        if byte_size <= self.max_bytes {
            self.used_bytes += byte_size;
            self.entries.insert(key, (value, byte_size));
        }
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        let idx = self.entries.get_index_of(key)?;
        let last = self.entries.len().saturating_sub(1);
        if idx != last {
            self.entries.move_index(idx, last);
        }
        self.entries.get(key).map(|(v, _)| v)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.used_bytes = 0;
    }
}

bitflags! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
    pub struct UiVisibilityFlags: u32 {
        const HIDE_LEADERBOARD      = 1 << 0;
        const HIDE_CHAT_INPUT       = 1 << 1;
        const HIDE_SEND_BTN         = 1 << 2;
        const HIDE_CHATBOX_FOOTER   = 1 << 3;
        const HIDE_CHAT_HEADER      = 1 << 4;
        const HIDE_COMMUNITY_HL     = 1 << 5;
        const HIDE_CHALLENGES       = 1 << 6;
        const HIDE_PINNED_HYPE      = 1 << 7;
        const HIDE_VOD_TS           = 1 << 8;
        const HIDE_BITS_BTN         = 1 << 9;
        const HIDE_HYPE_BTN         = 1 << 10;
        const HIDE_SUB_BTN          = 1 << 11;
        const HIDE_PRIME_OFFERS     = 1 << 12;
        const HIDE_UNFOLLOW_BTN     = 1 << 13;
        const HIDE_COMBOS_BTN       = 1 << 14;
        const HIDE_NOTIFY_BTN       = 1 << 15;
        const HIDE_POINTS_BTN       = 1 << 16;
        const HIDE_RECOMMENDED      = 1 << 17;
        const HIDE_LIVE_CHANNELS    = 1 << 18;
        const HIDE_ALSO_WATCH       = 1 << 19;
        const HIDE_STREAM_TOPBAR    = 1 << 20;
        const HIDE_PLAYER_CTRL      = 1 << 21;
        const HIDE_EXTENSIONS       = 1 << 22;
        const HIDE_CELEBRATIONS     = 1 << 23;
        const HIDE_STORIES          = 1 << 24;
    }
}

pub const UPSTREAM_NON_SERIALIZABLE_KEYS: [&str; 5] = [
    "app.7tv.token",
    "ui.emote_menu.usage",
    "ui.emote_menu.collapsed_sets",
    "chat.font-april-fools-dismissed",
    "chat.font-april-fools-2026-dismissed",
];

#[derive(Debug, Error)]
pub enum ConfigExportError {
    #[error("invalid SerializedSettings payload: `settings` must be an array")]
    SettingsNotArray,
    #[error("unknown or missing constructorName `{0}` for object setting `{1}`")]
    UnknownConstructor(String, String),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

pub fn parse_serialized_settings(raw_json: &str) -> Result<SerializedSettings, ConfigExportError> {
    let val: Value = serde_json::from_str(raw_json)?;
    let arr = val
        .get("settings")
        .and_then(Value::as_array)
        .ok_or(ConfigExportError::SettingsNotArray)?;

    let mut entries = Vec::with_capacity(arr.len());
    for item in arr {
        let entry: SerializedSettingEntry = serde_json::from_value(item.clone())?;
        if entry.ty == "object" {
            match entry.constructor_name.as_deref() {
                Some("Set") | Some("Map") => {}
                other => {
                    return Err(ConfigExportError::UnknownConstructor(
                        other.unwrap_or("<missing>").to_owned(),
                        entry.key,
                    ));
                }
            }
        }
        entries.push(entry);
    }
    Ok(SerializedSettings { settings: entries })
}

pub fn is_excluded_from_export(key: &str) -> bool {
    key == "app.version"
        || UPSTREAM_NON_SERIALIZABLE_KEYS.contains(&key)
        || key == "commands.song.oauth"
        || key == "rusttwitch.spam.bypass_char"
}

pub fn write_atomic_json(path: &Path, cfg: &SevenTvConfigV1) -> Result<(), ConfigExportError> {
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(cfg)?;
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub enum ChatEvent {
    Message(WireChatMessage),
    Emotes(ChannelLogin, Arc<[WireEmoteV3]>),
}

pub enum MediaCmd {
    Load(String),
    Pause(bool),
    Stop,
}

pub fn count_config_extra_keys(extra: &BTreeMap<String, Value>) -> usize {
    extra.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_evicts_oldest_by_bytes() {
        let mut lru = ByteBoundedLru::new(10);
        lru.insert("a", 1, 6);
        lru.insert("b", 2, 6);
        assert_eq!(lru.len(), 1);
        assert!(lru.get(&"a").is_none());
        assert_eq!(lru.get(&"b"), Some(&2));
    }

    #[test]
    fn settings_parser_enforces_array_and_constructor_name() {
        assert!(matches!(
            parse_serialized_settings(r#"{"settings": "not-an-array"}"#),
            Err(ConfigExportError::SettingsNotArray)
        ));
        assert!(matches!(
            parse_serialized_settings(
                r#"{"settings":[{"key":"x","type":"object","value":[],"timestamp":1}]}"#
            ),
            Err(ConfigExportError::UnknownConstructor(_, _))
        ));
        let ok = parse_serialized_settings(
            r#"{"settings":[{"key":"ui.emote_menu.favorites","type":"object","value":["id1"],"timestamp":1,"constructorName":"Set"}]}"#,
        )
        .expect("valid Set");
        assert_eq!(ok.settings.len(), 1);
    }

    #[test]
    fn export_exclusions_match_spec() {
        assert!(is_excluded_from_export("app.version"));
        for k in UPSTREAM_NON_SERIALIZABLE_KEYS {
            assert!(is_excluded_from_export(k));
        }
        assert!(is_excluded_from_export("commands.song.oauth"));
        assert!(!is_excluded_from_export("ui.emote_menu.favorites"));
        assert!(!is_excluded_from_export("highlights.custom"));
    }
}

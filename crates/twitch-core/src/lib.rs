pub mod boundaries;
pub mod cancel;
pub mod disk_cache;
pub mod events;
pub mod i18n;
pub mod logger;
pub mod paths;

pub use cancel::CoopCancel;
pub use disk_cache::{
    DEFAULT_DISK_CACHE_BYTES, DiskCacheError, DiskCacheManager, MAX_DISK_CACHE_BYTES,
    MIN_DISK_CACHE_BYTES,
};
pub use paths::{cache_dir, persistent_dir};

use bitflags::bitflags;
use indexmap::IndexMap;
use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::Hash;
use std::path::Path;
use std::sync::Arc;
use thiserror::Error;
use twitch_types::{
    ChannelLogin, SerializedSettingEntry, SerializedSettings, SevenTvConfigV1, UPSTREAM_NS_KEYS_V1,
    WireChatMessage, WireEmoteV3,
};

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
        if byte_size > self.max_bytes {
            return;
        }
        if let Some((_, old_sz)) = self.entries.shift_remove(&key) {
            self.used_bytes = self.used_bytes.saturating_sub(old_sz);
        }
        while self.used_bytes.saturating_add(byte_size) > self.max_bytes && !self.entries.is_empty()
        {
            if let Some((_, (_, evicted_sz))) = self.entries.shift_remove_index(0) {
                self.used_bytes = self.used_bytes.saturating_sub(evicted_sz);
            }
        }
        self.used_bytes = self.used_bytes.saturating_add(byte_size);
        self.entries.insert(key, (value, byte_size));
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

pub const UPSTREAM_NON_SERIALIZABLE_KEYS: [&str; 5] = UPSTREAM_NS_KEYS_V1;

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
    let write_res = (|| -> Result<(), std::io::Error> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(ConfigExportError::Io(e));
    }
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
    fn lru_handles_usize_max_without_overflow() {
        let mut lru = ByteBoundedLru::new(10);
        lru.insert("keep", 1, 6);
        lru.insert("huge", 2, usize::MAX);
        assert_eq!(lru.len(), 1);
        assert_eq!(lru.used_bytes(), 6);
        assert_eq!(lru.get(&"keep"), Some(&1));
        assert!(lru.get(&"huge").is_none());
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
        assert!(matches!(
            parse_serialized_settings(
                r#"{"settings":[{"key":"x","type":"object","value":[],"timestamp":1,"constructorName":"WeakMap"}]}"#
            ),
            Err(ConfigExportError::UnknownConstructor(_, _))
        ));
        let ok_set = parse_serialized_settings(
            r#"{"settings":[{"key":"ui.emote_menu.favorites","type":"object","value":["id1"],"timestamp":1,"constructorName":"Set"}]}"#,
        )
        .expect("valid Set");
        assert_eq!(ok_set.settings.len(), 1);

        let ok_map = parse_serialized_settings(
            r#"{"settings":[{"key":"highlights.custom","type":"object","value":[],"timestamp":1,"constructorName":"Map"}]}"#,
        )
        .expect("valid Map");
        assert_eq!(ok_map.settings.len(), 1);
    }

    #[test]
    fn export_exclusions_match_spec() {
        assert!(is_excluded_from_export("app.version"));
        for k in UPSTREAM_NON_SERIALIZABLE_KEYS {
            assert!(is_excluded_from_export(k));
        }
        assert!(is_excluded_from_export("commands.song.oauth"));
        assert!(is_excluded_from_export("rusttwitch.spam.bypass_char"));
        assert!(!is_excluded_from_export("ui.emote_menu.favorites"));
        assert!(!is_excluded_from_export("highlights.custom"));
    }

    #[test]
    fn persistent_and_cache_dirs_respect_env_overrides() {
        let base =
            std::env::temp_dir().join(format!("rusttwitch_paths_test_{}", std::process::id()));
        let data = base.join("data_dir");
        let cache = base.join("cache_dir");
        // SAFETY: isolated test uses unique env vars not read concurrently in this crate's tests.
        unsafe {
            std::env::set_var("RUSTTWITCH_DATA_DIR", &data);
            std::env::set_var("RUSTTWITCH_CACHE_DIR", &cache);
        }
        assert_eq!(persistent_dir(), data);
        assert_eq!(cache_dir(), cache);
        assert!(data.is_dir());
        assert!(cache.is_dir());
        unsafe {
            std::env::remove_var("RUSTTWITCH_DATA_DIR");
            std::env::remove_var("RUSTTWITCH_CACHE_DIR");
        }
        let _ = std::fs::remove_dir_all(&base);
    }
}

use std::path::PathBuf;

/// Persistent data directory for config, state, and sealed credentials (RFD 0001 C5.3).
///
/// Resolution order:
/// 1. `RUSTTWITCH_DATA_DIR` (if set and non-whitespace; used for isolated tests).
/// 2. `$HOME/data` (if `HOME` is set and non-whitespace).
/// 3. webOS fallback `/media/developer/apps/usr/palm/applications/org.rusttwitch.app/data`.
pub fn persistent_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("RUSTTWITCH_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            let _ = std::fs::create_dir_all(&p);
            return p;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed).join("data");
            if std::fs::create_dir_all(&p).is_ok() {
                return p;
            }
        }
    }
    let webos_fallback =
        PathBuf::from("/media/developer/apps/usr/palm/applications/org.rusttwitch.app/data");
    let _ = std::fs::create_dir_all(&webos_fallback);
    webos_fallback
}

/// Ephemeral cache directory for thumbnails, emote payloads, and HTTP caches (RFD 0001 C5.3).
///
/// Resolution order:
/// 1. `RUSTTWITCH_CACHE_DIR` (if set and non-whitespace; used for isolated tests).
/// 2. `/tmp/org.rusttwitch.app/cache`.
pub fn cache_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("RUSTTWITCH_CACHE_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            let _ = std::fs::create_dir_all(&p);
            return p;
        }
    }
    let p = PathBuf::from("/tmp/org.rusttwitch.app/cache");
    let _ = std::fs::create_dir_all(&p);
    p
}

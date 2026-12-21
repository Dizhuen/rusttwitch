use indexmap::IndexMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

pub const DEFAULT_DISK_CACHE_BYTES: usize = 128 * 1024 * 1024; // 128 MiB
pub const MIN_DISK_CACHE_BYTES: usize = 64 * 1024 * 1024; // 64 MiB
pub const MAX_DISK_CACHE_BYTES: usize = 512 * 1024 * 1024; // 512 MiB
const MAX_KEY_PREFIX_BYTES: usize = 120;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Error)]
pub enum DiskCacheError {
    #[error("invalid cache key: {0}")]
    InvalidKey(String),
    #[error("cache entry size {size} exceeds max cache limit {max}")]
    EntryTooLarge { size: usize, max: usize },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

struct CacheEntry {
    filename: String,
    size: usize,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Ephemeral atomic disk cache manager with 50% emergency eviction (RFD 0001 C5.3).
pub struct DiskCacheManager {
    root: PathBuf,
    max_bytes: usize,
    used_bytes: usize,
    entries: IndexMap<String, CacheEntry>,
}

impl DiskCacheManager {
    /// Creates a cache manager rooted at `root`, clamping `max_bytes` to `64 MiB..=512 MiB`.
    pub fn new(root: impl Into<PathBuf>, max_bytes: usize) -> Self {
        let clamped = max_bytes.clamp(MIN_DISK_CACHE_BYTES, MAX_DISK_CACHE_BYTES);
        Self::build(root.into(), clamped)
    }

    #[cfg(test)]
    fn with_test_limit(root: impl Into<PathBuf>, max_bytes: usize) -> Self {
        Self::build(root.into(), max_bytes)
    }

    fn build(root: PathBuf, max_bytes: usize) -> Self {
        let _ = fs::create_dir_all(&root);
        let mut mgr = Self {
            root,
            max_bytes,
            used_bytes: 0,
            entries: IndexMap::new(),
        };
        mgr.scan_existing();
        mgr
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    pub fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Rejects path traversal attempts and produces a collision-free, length-bounded filename.
    ///
    /// Distinct keys with punctuation (e.g. `"emote:123"` vs `"emote?123"`) and long keys
    /// (> 255 bytes) map to unique names via a deterministic 64-bit FNV-1a hex suffix.
    pub fn sanitize_key(key: &str) -> Result<String, DiskCacheError> {
        if key.is_empty()
            || key == "."
            || key == ".."
            || key.contains("..")
            || key.contains('/')
            || key.contains('\\')
            || key.contains('\0')
            || key.starts_with('.')
        {
            return Err(DiskCacheError::InvalidKey(key.to_owned()));
        }
        let mut prefix = String::with_capacity(key.len().min(MAX_KEY_PREFIX_BYTES));
        for ch in key.chars() {
            if prefix.len() >= MAX_KEY_PREFIX_BYTES {
                break;
            }
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                prefix.push(ch);
            } else {
                prefix.push('_');
            }
        }
        if prefix.is_empty() || prefix.starts_with('.') {
            return Err(DiskCacheError::InvalidKey(key.to_owned()));
        }
        let hash = fnv1a_64(key.as_bytes());
        Ok(format!("{prefix}_{hash:016x}"))
    }

    fn scan_existing(&mut self) {
        let Ok(read_dir) = fs::read_dir(&self.root) else {
            return;
        };
        let mut found: Vec<(std::time::SystemTime, String, usize)> = Vec::new();
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.ends_with(".tmp") {
                continue;
            }
            // Use symlink_metadata so symlinks are skipped and never counted or followed.
            if let Ok(meta) = fs::symlink_metadata(entry.path())
                && !meta.file_type().is_symlink()
                && meta.is_file()
            {
                let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                found.push((mtime, name, meta.len() as usize));
            }
        }
        found.sort_by_key(|(mtime, _, _)| *mtime);
        for (_, name, size) in found {
            self.used_bytes = self.used_bytes.saturating_add(size);
            self.entries.insert(
                name.clone(),
                CacheEntry {
                    filename: name,
                    size,
                },
            );
        }
    }

    /// Writes `data` atomically (`tmp -> sync_all -> rename`), evicting oldest entries down to
    /// 50% of `max_bytes` if inserting would exceed the cap.
    ///
    /// In-memory index and accounting are only updated after the temp write, sync, and rename
    /// succeed so I/O failures leave existing entries consistent.
    pub fn put(&mut self, key: &str, data: &[u8]) -> Result<PathBuf, DiskCacheError> {
        let safe = Self::sanitize_key(key)?;
        if data.len() > self.max_bytes {
            return Err(DiskCacheError::EntryTooLarge {
                size: data.len(),
                max: self.max_bytes,
            });
        }
        fs::create_dir_all(&self.root)?;

        // Write and sync the temp file BEFORE mutating in-memory accounting or evicting prev.
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = self
            .root
            .join(format!(".{safe}.{}.{seq}.tmp", std::process::id()));
        let final_path = self.root.join(&safe);
        let write_res = (|| -> Result<(), std::io::Error> {
            let mut f = File::create(&tmp_path)?;
            f.write_all(data)?;
            f.sync_all()?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&tmp_path);
            return Err(DiskCacheError::Io(e));
        }

        let prev_size = self.entries.get(&safe).map(|e| e.size).unwrap_or(0);
        let projected_without_prev = self.used_bytes.saturating_sub(prev_size);
        let needs_evict = projected_without_prev.saturating_add(data.len()) > self.max_bytes;

        if let Err(e) = fs::rename(&tmp_path, &final_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(DiskCacheError::Io(e));
        }

        // Rename succeeded — now commit index update and run emergency eviction if needed.
        if let Some(prev) = self.entries.shift_remove(&safe) {
            self.used_bytes = self.used_bytes.saturating_sub(prev.size);
        }
        if needs_evict {
            let target = self.max_bytes / 2;
            self.evict_until(target, data.len());
        }
        self.used_bytes = self.used_bytes.saturating_add(data.len());
        self.entries.insert(
            safe.clone(),
            CacheEntry {
                filename: safe,
                size: data.len(),
            },
        );
        Ok(final_path)
    }

    pub fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, DiskCacheError> {
        let safe = Self::sanitize_key(key)?;
        let Some(idx) = self.entries.get_index_of(&safe) else {
            return Ok(None);
        };
        let last = self.entries.len().saturating_sub(1);
        if idx != last {
            self.entries.move_index(idx, last);
        }
        let path = self.root.join(&safe);
        match fs::read(&path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if let Some(removed) = self.entries.shift_remove(&safe) {
                    self.used_bytes = self.used_bytes.saturating_sub(removed.size);
                }
                Ok(None)
            }
            Err(e) => Err(DiskCacheError::Io(e)),
        }
    }

    pub fn remove(&mut self, key: &str) -> Result<bool, DiskCacheError> {
        let safe = Self::sanitize_key(key)?;
        let Some(removed) = self.entries.shift_remove(&safe) else {
            return Ok(false);
        };
        self.used_bytes = self.used_bytes.saturating_sub(removed.size);
        let _ = fs::remove_file(self.root.join(removed.filename));
        Ok(true)
    }

    pub fn clear(&mut self) {
        for (_, entry) in self.entries.drain(..) {
            let _ = fs::remove_file(self.root.join(entry.filename));
        }
        self.used_bytes = 0;
    }

    fn evict_until(&mut self, target_bytes: usize, incoming_bytes: usize) {
        while !self.entries.is_empty()
            && (self.used_bytes > target_bytes
                || self.used_bytes.saturating_add(incoming_bytes) > self.max_bytes)
        {
            if let Some((_, oldest)) = self.entries.shift_remove_index(0) {
                self.used_bytes = self.used_bytes.saturating_sub(oldest.size);
                let _ = fs::remove_file(self.root.join(oldest.filename));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache_dir(label: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rusttwitch_disk_cache_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn clamps_max_bytes_to_64_512_mib() {
        let dir = temp_cache_dir("clamp");
        let low = DiskCacheManager::new(&dir, 1024);
        assert_eq!(low.max_bytes(), MIN_DISK_CACHE_BYTES);
        let high = DiskCacheManager::new(&dir, 2 * 1024 * 1024 * 1024);
        assert_eq!(high.max_bytes(), MAX_DISK_CACHE_BYTES);
        let def = DiskCacheManager::new(&dir, DEFAULT_DISK_CACHE_BYTES);
        assert_eq!(def.max_bytes(), 128 * 1024 * 1024);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_path_traversal_keys() {
        let dir = temp_cache_dir("traversal");
        let mut mgr = DiskCacheManager::with_test_limit(&dir, 1024);
        for bad in ["", ".", "..", "../secret", "a/b", "a\\b", ".hidden", "x\0y"] {
            assert!(matches!(
                mgr.put(bad, b"x"),
                Err(DiskCacheError::InvalidKey(_))
            ));
            assert!(matches!(mgr.get(bad), Err(DiskCacheError::InvalidKey(_))));
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn punctuation_keys_do_not_collide_and_long_keys_succeed() {
        let dir = temp_cache_dir("collision");
        let mut mgr = DiskCacheManager::with_test_limit(&dir, 4096);
        mgr.put("emote:123", b"colon").unwrap();
        mgr.put("emote?123", b"query").unwrap();
        assert_eq!(
            mgr.get("emote:123").unwrap().as_deref(),
            Some(&b"colon"[..])
        );
        assert_eq!(
            mgr.get("emote?123").unwrap().as_deref(),
            Some(&b"query"[..])
        );

        let long_a = format!("{}a", "x".repeat(300));
        let long_b = format!("{}b", "x".repeat(300));
        mgr.put(&long_a, b"long_a").unwrap();
        mgr.put(&long_b, b"long_b").unwrap();
        assert_eq!(mgr.get(&long_a).unwrap().as_deref(), Some(&b"long_a"[..]));
        assert_eq!(mgr.get(&long_b).unwrap().as_deref(), Some(&b"long_b"[..]));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn failed_overwrite_preserves_existing_entry_and_leaves_no_tmp() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_cache_dir("readonly");
        let mut mgr = DiskCacheManager::with_test_limit(&dir, 1024);
        mgr.put("keep_me", b"original_data").unwrap();
        assert_eq!(mgr.used_bytes(), 13);

        let orig_perms = fs::metadata(&dir).unwrap().permissions();
        let mut ro = orig_perms.clone();
        ro.set_mode(0o555);
        fs::set_permissions(&dir, ro).unwrap();

        let overwrite_res = mgr.put("keep_me", b"new_data_attempt");
        // Restore permissions so cleanup works regardless of assertion outcome.
        fs::set_permissions(&dir, orig_perms).unwrap();

        // When running as root, chmod 0o555 still allows writes; only assert failure path if it errored.
        if overwrite_res.is_err() {
            assert_eq!(mgr.used_bytes(), 13);
            assert_eq!(mgr.entry_count(), 1);
            assert_eq!(
                mgr.get("keep_me").unwrap().as_deref(),
                Some(&b"original_data"[..])
            );
            let tmp_count = fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
                .count();
            assert_eq!(tmp_count, 0);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_put_get_and_50pct_emergency_eviction() {
        let dir = temp_cache_dir("evict");
        let mut mgr = DiskCacheManager::with_test_limit(&dir, 100);
        mgr.put("k1", &[1u8; 30]).unwrap();
        mgr.put("k2", &[2u8; 30]).unwrap();
        mgr.put("k3", &[3u8; 30]).unwrap();
        assert_eq!(mgr.used_bytes(), 90);
        // Touch k1 so k2 becomes the oldest
        assert_eq!(mgr.get("k1").unwrap().unwrap().len(), 30);
        // Adding 20 bytes exceeds 100 -> evict oldest down to <= 50 before inserting (k2 + k3 evicted, k1 kept at 30 <= 50)
        mgr.put("k4", &[4u8; 20]).unwrap();
        assert!(mgr.get("k2").unwrap().is_none());
        assert!(mgr.get("k3").unwrap().is_none());
        assert_eq!(mgr.get("k1").unwrap().unwrap(), vec![1u8; 30]);
        assert_eq!(mgr.get("k4").unwrap().unwrap(), vec![4u8; 20]);
        assert_eq!(mgr.used_bytes(), 50);
        assert!(matches!(
            mgr.put("huge", &[0u8; 101]),
            Err(DiskCacheError::EntryTooLarge { .. })
        ));
        let _ = fs::remove_dir_all(&dir);
    }
}

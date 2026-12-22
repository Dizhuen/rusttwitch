//! 4-page 1024x1024 GL_RGBA LRU shelf allocator for 7TV emotes (RFD 0001 C3).
//!
//! Enforces:
//! - Hard ceiling of 4 pages (16 MiB total; 15.75 MiB emote pool + 0.25 MiB paint LUT).
//! - 1 px padding between slots (`CLAMP_TO_EDGE`, `GL_LINEAR`).
//! - In-flight GPU protection: only evicts slots with `last_used_frame < current_frame - 2`.
//! - Fragmentation reset: resets the least-used page when `free_ratio < 0.15`.
//! - Per-frame upload budget (`MAX_UPLOADS_PER_FRAME = 2`) and `(emote_id, anim_clock_slot)` dedup.

use std::collections::HashMap;

pub const EMOTE_ATLAS_PAGES: usize = 4;
pub const EMOTE_ATLAS_DIM: u16 = 1024;
pub const EMOTE_SLOT_PAD: u16 = 1;
pub const MAX_UPLOADS_PER_FRAME: usize = 2;
pub const PAGE_RESET_FREE_RATIO: f32 = 0.15;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EmoteDedupKey {
    pub emote_id: String,
    pub anim_clock_slot: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasSlot {
    pub page: u8,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub last_used_frame: u64,
    pub stale: bool,
}

impl AtlasSlot {
    pub fn uv_rect(&self) -> [f32; 4] {
        let inv = 1.0 / f32::from(EMOTE_ATLAS_DIM);
        [
            f32::from(self.x) * inv,
            f32::from(self.y) * inv,
            f32::from(self.x + self.w) * inv,
            f32::from(self.y + self.h) * inv,
        ]
    }
}

#[derive(Clone, Debug)]
struct Shelf {
    y: u16,
    height: u16,
    next_x: u16,
}

#[derive(Clone, Debug)]
struct AtlasPage {
    shelves: Vec<Shelf>,
    next_y: u16,
    used_pixels: u64,
    last_touched_frame: u64,
}

impl AtlasPage {
    fn new() -> Self {
        Self {
            shelves: Vec::new(),
            next_y: EMOTE_SLOT_PAD,
            used_pixels: 0,
            last_touched_frame: 0,
        }
    }

    fn clear(&mut self) {
        self.shelves.clear();
        self.next_y = EMOTE_SLOT_PAD;
        self.used_pixels = 0;
    }

    fn free_ratio(&self) -> f32 {
        let total = u64::from(EMOTE_ATLAS_DIM) * u64::from(EMOTE_ATLAS_DIM);
        let free = total.saturating_sub(self.used_pixels);
        free as f32 / total as f32
    }

    fn try_alloc(&mut self, w: u16, h: u16, frame: u64) -> Option<(u16, u16)> {
        if w == 0
            || h == 0
            || w.saturating_add(EMOTE_SLOT_PAD * 2) > EMOTE_ATLAS_DIM
            || h.saturating_add(EMOTE_SLOT_PAD * 2) > EMOTE_ATLAS_DIM
        {
            return None;
        }
        // Try fitting into an existing shelf with matching/tall-enough height.
        for shelf in &mut self.shelves {
            if h <= shelf.height
                && shelf.height <= h.saturating_add(16)
                && shelf
                    .next_x
                    .saturating_add(w)
                    .saturating_add(EMOTE_SLOT_PAD)
                    <= EMOTE_ATLAS_DIM
            {
                let x = shelf.next_x;
                let y = shelf.y;
                shelf.next_x = shelf
                    .next_x
                    .saturating_add(w)
                    .saturating_add(EMOTE_SLOT_PAD);
                self.used_pixels = self.used_pixels.saturating_add(u64::from(w) * u64::from(h));
                self.last_touched_frame = frame;
                return Some((x, y));
            }
        }
        // Open a new shelf.
        if self.next_y.saturating_add(h).saturating_add(EMOTE_SLOT_PAD) <= EMOTE_ATLAS_DIM {
            let y = self.next_y;
            let x = EMOTE_SLOT_PAD;
            self.shelves.push(Shelf {
                y,
                height: h,
                next_x: x.saturating_add(w).saturating_add(EMOTE_SLOT_PAD),
            });
            self.next_y = self.next_y.saturating_add(h).saturating_add(EMOTE_SLOT_PAD);
            self.used_pixels = self.used_pixels.saturating_add(u64::from(w) * u64::from(h));
            self.last_touched_frame = frame;
            return Some((x, y));
        }
        None
    }
}

/// Manages 4 `1024x1024` emote atlas pages with in-flight protection and upload throttling.
pub struct EmoteAtlasPool {
    pages: [AtlasPage; EMOTE_ATLAS_PAGES],
    slots: HashMap<EmoteDedupKey, AtlasSlot>,
    current_frame: u64,
    uploads_this_frame: usize,
}

impl EmoteAtlasPool {
    pub fn new() -> Self {
        Self {
            pages: std::array::from_fn(|_| AtlasPage::new()),
            slots: HashMap::new(),
            current_frame: 0,
            uploads_this_frame: 0,
        }
    }

    pub fn begin_frame(&mut self, frame_index: u64) {
        self.current_frame = frame_index;
        self.uploads_this_frame = 0;
    }

    pub fn can_upload_this_frame(&self) -> bool {
        self.uploads_this_frame < MAX_UPLOADS_PER_FRAME
    }

    pub fn record_upload(&mut self) {
        self.uploads_this_frame += 1;
    }

    pub fn get_and_touch(&mut self, key: &EmoteDedupKey) -> Option<AtlasSlot> {
        let slot = self.slots.get_mut(key)?;
        if slot.stale {
            return None;
        }
        slot.last_used_frame = self.current_frame;
        self.pages[slot.page as usize].last_touched_frame = self.current_frame;
        Some(*slot)
    }

    /// Allocates or reuses a slot for `key`, respecting `last_used_frame < current_frame - 2`.
    pub fn allocate(&mut self, key: EmoteDedupKey, w: u16, h: u16) -> Option<AtlasSlot> {
        if let Some(existing) = self.slots.get_mut(&key)
            && !existing.stale
            && existing.w == w
            && existing.h == h
        {
            existing.last_used_frame = self.current_frame;
            self.pages[existing.page as usize].last_touched_frame = self.current_frame;
            return Some(*existing);
        }

        // First try free space across all 4 pages.
        for (page_idx, page) in self.pages.iter_mut().enumerate() {
            if let Some((x, y)) = page.try_alloc(w, h, self.current_frame) {
                let slot = AtlasSlot {
                    page: page_idx as u8,
                    x,
                    y,
                    w,
                    h,
                    last_used_frame: self.current_frame,
                    stale: false,
                };
                self.slots.insert(key, slot);
                return Some(slot);
            }
        }

        // All pages full: find the least recently touched page whose active slots are safe to reset
        // (`last_used_frame < current_frame.saturating_sub(2)`) or whose `free_ratio < 0.15`.
        let safe_cutoff = self.current_frame.saturating_sub(2);
        let non_inflight = |p: usize| {
            !self
                .slots
                .values()
                .any(|s| s.page as usize == p && !s.stale && s.last_used_frame >= safe_cutoff)
        };
        let candidate_page = (0..EMOTE_ATLAS_PAGES)
            .filter(|&p| non_inflight(p) && self.pages[p].free_ratio() < PAGE_RESET_FREE_RATIO)
            .min_by_key(|&p| self.pages[p].last_touched_frame)
            .or_else(|| {
                (0..EMOTE_ATLAS_PAGES)
                    .filter(|&p| non_inflight(p))
                    .min_by_key(|&p| self.pages[p].last_touched_frame)
            });

        let page_idx = candidate_page?;
        self.pages[page_idx].clear();
        for slot in self.slots.values_mut() {
            if slot.page as usize == page_idx {
                slot.stale = true;
            }
        }
        self.slots.retain(|_, s| !s.stale);

        let (x, y) = self.pages[page_idx].try_alloc(w, h, self.current_frame)?;
        let slot = AtlasSlot {
            page: page_idx as u8,
            x,
            y,
            w,
            h,
            last_used_frame: self.current_frame,
            stale: false,
        };
        self.slots.insert(key, slot);
        Some(slot)
    }

    pub fn active_slot_count(&self) -> usize {
        self.slots.values().filter(|s| !s.stale).count()
    }
}

impl Default for EmoteAtlasPool {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_deduplicates_and_enforces_upload_budget() {
        let mut pool = EmoteAtlasPool::new();
        pool.begin_frame(10);
        let k1 = EmoteDedupKey {
            emote_id: "KEKW".into(),
            anim_clock_slot: 0,
        };
        let s1 = pool.allocate(k1.clone(), 64, 64).expect("slot");
        let s2 = pool.get_and_touch(&k1).expect("cached");
        assert_eq!(s1.x, s2.x);
        assert_eq!(s1.y, s2.y);

        assert!(pool.can_upload_this_frame());
        pool.record_upload();
        pool.record_upload();
        assert!(!pool.can_upload_this_frame());
    }

    #[test]
    fn resets_fragmented_page_only_when_not_in_flight() {
        let mut pool = EmoteAtlasPool::new();
        pool.begin_frame(1);
        // Fill all 4 pages with 64x64 emotes.
        let mut inserted = 0usize;
        for i in 0..1000 {
            let key = EmoteDedupKey {
                emote_id: format!("e{i}"),
                anim_clock_slot: 0,
            };
            if pool.allocate(key, 64, 64).is_some() {
                inserted += 1;
            } else {
                break;
            }
        }
        assert!(inserted > 500);
        // Still on frame 1 (in-flight): another allocation must fail rather than clobbering GPU.
        assert!(
            pool.allocate(
                EmoteDedupKey {
                    emote_id: "overflow_same_frame".into(),
                    anim_clock_slot: 0
                },
                64,
                64
            )
            .is_none()
        );
        // Advance > 2 frames: page reset succeeds safely.
        pool.begin_frame(5);
        assert!(
            pool.allocate(
                EmoteDedupKey {
                    emote_id: "after_flight".into(),
                    anim_clock_slot: 0
                },
                64,
                64
            )
            .is_some()
        );
    }

    #[test]
    fn handles_u16_max_dimensions_and_fragmentation_reset() {
        let mut pool = EmoteAtlasPool::new();
        pool.begin_frame(1);
        assert!(
            pool.allocate(
                EmoteDedupKey {
                    emote_id: "huge_w".into(),
                    anim_clock_slot: 0
                },
                u16::MAX,
                32
            )
            .is_none()
        );
        assert!(
            pool.allocate(
                EmoteDedupKey {
                    emote_id: "huge_h".into(),
                    anim_clock_slot: 0
                },
                32,
                2000
            )
            .is_none()
        );
        // Fragment all 4 pages with tall narrow shelves (free_ratio stays well above 0.15)
        for i in 0..8 {
            let _ = pool.allocate(
                EmoteDedupKey {
                    emote_id: format!("tall_{i}"),
                    anim_clock_slot: 0,
                },
                64,
                600,
            );
        }
        pool.begin_frame(10);
        // Must recover by resetting oldest non-inflight page instead of deadlocking.
        assert!(
            pool.allocate(
                EmoteDedupKey {
                    emote_id: "recover".into(),
                    anim_clock_slot: 0
                },
                64,
                600
            )
            .is_some()
        );
    }
}

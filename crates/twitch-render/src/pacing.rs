//! 60 FPS frame pacer and phase profiler (RFD 0001 C3).

use std::time::{Duration, Instant};

pub const DEFAULT_TARGET_FPS: u32 = 60;
pub const IDLE_WAIT_TIMEOUT_MS: i32 = 500;
pub const OVER_16_6MS_THRESHOLD_US: u64 = 16_600;

/// Per-frame timing breakdown in microseconds (RFD 0001 C3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FramePhaseSample {
    pub input_us: u64,
    pub bridge_sync_us: u64,
    pub ui_build_us: u64,
    pub tessellate_us: u64,
    pub gpu_upload_us: u64,
    pub gpu_draw_us: u64,
    pub swap_us: u64,
    pub total_us: u64,
    pub texture_uploads: u32,
}

/// Rolling summary statistics for the frame phase profiler.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProfilerSummary {
    pub frames_recorded: u64,
    pub over_budget_frames: u64,
    pub last_total_us: u64,
    pub p95_total_us: u64,
    pub p95_gpu_upload_us: u64,
    pub avg_fps_x10: u32,
}

/// Ring-buffered profiler tracking frame phase budgets against `16_600 us`.
pub struct FramePhaseProfiler {
    ring: [FramePhaseSample; 120],
    len: usize,
    cursor: usize,
    frames_recorded: u64,
    over_budget_frames: u64,
}

impl FramePhaseProfiler {
    pub fn new() -> Self {
        Self {
            ring: [FramePhaseSample::default(); 120],
            len: 0,
            cursor: 0,
            frames_recorded: 0,
            over_budget_frames: 0,
        }
    }

    pub fn record(&mut self, sample: FramePhaseSample) {
        self.ring[self.cursor] = sample;
        self.cursor = (self.cursor + 1) % self.ring.len();
        if self.len < self.ring.len() {
            self.len += 1;
        }
        self.frames_recorded += 1;
        if sample.total_us > OVER_16_6MS_THRESHOLD_US {
            self.over_budget_frames += 1;
        }
    }

    pub fn summary(&self) -> ProfilerSummary {
        if self.len == 0 {
            return ProfilerSummary::default();
        }
        let mut totals = [0u64; 120];
        let mut uploads = [0u64; 120];
        let mut sum_total = 0u64;
        for i in 0..self.len {
            let s = self.ring[i];
            totals[i] = s.total_us;
            uploads[i] = s.gpu_upload_us;
            sum_total = sum_total.saturating_add(s.total_us);
        }
        totals[..self.len].sort_unstable();
        uploads[..self.len].sort_unstable();
        let p95_idx = ((self.len.saturating_sub(1)) * 95) / 100;
        let last_idx = if self.cursor == 0 {
            self.len - 1
        } else {
            self.cursor - 1
        };
        let avg_us = (sum_total / self.len as u64).max(1);
        let avg_fps_x10 = ((10_000_000u64 / avg_us).min(600)) as u32;
        ProfilerSummary {
            frames_recorded: self.frames_recorded,
            over_budget_frames: self.over_budget_frames,
            last_total_us: self.ring[last_idx].total_us,
            p95_total_us: totals[p95_idx],
            p95_gpu_upload_us: uploads[p95_idx],
            avg_fps_x10,
        }
    }
}

impl Default for FramePhaseProfiler {
    fn default() -> Self {
        Self::new()
    }
}

/// Adaptive 60 FPS frame pacer that sleeps up to `IDLE_WAIT_TIMEOUT_MS` when the UI is idle.
pub struct FramePacer {
    frame_interval: Duration,
    last_frame_at: Instant,
    active_until: Instant,
}

impl FramePacer {
    pub fn new(target_fps: u32) -> Self {
        let fps = target_fps.max(1);
        let now = Instant::now();
        Self {
            frame_interval: Duration::from_micros(1_000_000 / u64::from(fps)),
            last_frame_at: now,
            active_until: now + Duration::from_millis(500),
        }
    }

    /// Marks the UI as active for `duration` (e.g. during input, animations, or live chat).
    pub fn mark_active_for(&mut self, now: Instant, duration: Duration) {
        let target = now + duration;
        if target > self.active_until {
            self.active_until = target;
        }
    }

    pub fn is_active(&self, now: Instant) -> bool {
        now < self.active_until
    }

    /// Computes the optimal `wait_event_timeout` in milliseconds for the next loop iteration.
    pub fn next_wait_timeout_ms(&self, now: Instant, needs_redraw: bool) -> i32 {
        if needs_redraw {
            return 0;
        }
        if !self.is_active(now) {
            return IDLE_WAIT_TIMEOUT_MS;
        }
        let next_deadline = self.last_frame_at + self.frame_interval;
        if now >= next_deadline {
            1
        } else {
            let rem = next_deadline.saturating_duration_since(now);
            (rem.as_millis() as i32).clamp(1, 16)
        }
    }

    pub fn on_frame_presented(&mut self, now: Instant) {
        self.last_frame_at = now;
    }
}

impl Default for FramePacer {
    fn default() -> Self {
        Self::new(DEFAULT_TARGET_FPS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiler_computes_p95_and_over_budget_count() {
        let mut prof = FramePhaseProfiler::new();
        for i in 0..100u64 {
            prof.record(FramePhaseSample {
                total_us: if i < 95 { 8_000 } else { 19_000 },
                gpu_upload_us: if i < 95 { 900 } else { 2_400 },
                ..Default::default()
            });
        }
        let s = prof.summary();
        assert_eq!(s.frames_recorded, 100);
        assert_eq!(s.over_budget_frames, 5);
        assert_eq!(s.p95_total_us, 8_000);
        assert_eq!(s.p95_gpu_upload_us, 900);
    }

    #[test]
    fn pacer_parks_in_idle_and_paces_when_active() {
        let now = Instant::now();
        let mut pacer = FramePacer::new(60);
        assert_eq!(pacer.next_wait_timeout_ms(now, true), 0);
        pacer.on_frame_presented(now);
        assert!(pacer.next_wait_timeout_ms(now + Duration::from_millis(2), false) <= 16);
        let later = now + Duration::from_secs(2);
        assert_eq!(
            pacer.next_wait_timeout_ms(later, false),
            IDLE_WAIT_TIMEOUT_MS
        );
    }
}

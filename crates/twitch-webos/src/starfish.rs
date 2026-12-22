//! LG webOS 3.5 Starfish hardware H.264/AAC player (`libplayerAPIs.so.1` + `libAcbAPI.so.1`).
//!
//! Uses runtime `dlopen`/`dlsym` so desktop Linux builds and CI run with zero webOS SDK linking,
//! while LG webOS 3.5 hardware activates the real Starfish `BUFFERSTREAM` video plane behind
//! our `alpha == 0` GLES2 punch-through framebuffer.

use crate::build_starfish_load_json;
use std::ffi::{CString, c_void};
use std::os::raw::{c_char, c_int, c_long, c_uint};

#[cfg(unix)]
unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StarfishBackend {
    HardwareWebOs,
    DesktopPreview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Buffering,
    Playing,
    Paused,
    Stopped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StarfishTelemetry {
    pub video_frames_fed: u64,
    pub audio_frames_fed: u64,
    pub bytes_fed: u64,
    pub last_pts_ns: u64,
}

type AcbCreateFn = unsafe extern "C" fn() -> c_long;
type AcbInitFn = unsafe extern "C" fn(c_long, c_long, *const c_char, *const c_void) -> c_int;
type AcbSetDisplayWinFn =
    unsafe extern "C" fn(c_long, c_long, c_long, c_long, c_long, c_int, *mut c_long) -> c_int;
type AcbSetStateFn = unsafe extern "C" fn(c_long, c_long, c_long, *mut c_long) -> c_int;
type AcbDestroyFn = unsafe extern "C" fn(c_long) -> c_int;

type NdlInitFn = unsafe extern "C" fn(*const c_char) -> c_int;
type NdlLoadFn = unsafe extern "C" fn(*const c_char) -> c_int;
type NdlPlayFn = unsafe extern "C" fn() -> c_int;
type NdlPauseFn = unsafe extern "C" fn() -> c_int;
type NdlFeedFn = unsafe extern "C" fn(*const u8, c_uint, u64, c_int) -> c_int;
type NdlUnloadFn = unsafe extern "C" fn() -> c_int;

struct WebOsHardwareHandles {
    _acb_lib: *mut c_void,
    _media_lib: *mut c_void,
    acb_id: c_long,
    acb_set_state: Option<AcbSetStateFn>,
    acb_destroy: Option<AcbDestroyFn>,
    ndl_load: Option<NdlLoadFn>,
    ndl_play: Option<NdlPlayFn>,
    ndl_pause: Option<NdlPauseFn>,
    ndl_feed: Option<NdlFeedFn>,
    ndl_unload: Option<NdlUnloadFn>,
}

// Safety: Starfish handles are owned exclusively by the dedicated HLS playback worker thread.
unsafe impl Send for WebOsHardwareHandles {}

/// Unified LG webOS 3.5 Starfish / Desktop Preview stream player.
pub struct StarfishPlayer {
    backend: StarfishBackend,
    state: PlaybackState,
    telemetry: StarfishTelemetry,
    hw: Option<WebOsHardwareHandles>,
}

impl StarfishPlayer {
    pub fn open(is_webos: bool) -> Self {
        if is_webos && let Some(hw) = Self::try_open_webos_hw() {
            twitch_core::rtw_info!(
                "starfish",
                "Starfish hardware decoder ready (AcbAPI + NDL/Starfish)"
            );
            return Self {
                backend: StarfishBackend::HardwareWebOs,
                state: PlaybackState::Idle,
                telemetry: StarfishTelemetry::default(),
                hw: Some(hw),
            };
        }
        Self {
            backend: StarfishBackend::DesktopPreview,
            state: PlaybackState::Idle,
            telemetry: StarfishTelemetry::default(),
            hw: None,
        }
    }

    #[cfg(unix)]
    fn try_open_webos_hw() -> Option<WebOsHardwareHandles> {
        unsafe {
            let mut acb_lib = std::ptr::null_mut();
            for path in ["/usr/lib/libAcbAPI.so.1", "libAcbAPI.so.1"] {
                if let Ok(c) = CString::new(path) {
                    acb_lib = dlopen(c.as_ptr(), 1);
                    if !acb_lib.is_null() {
                        break;
                    }
                }
            }

            let mut media_lib = std::ptr::null_mut();
            for path in [
                "/usr/lib/libNDL_directmedia.so.1",
                "/usr/lib/libplayerAPIs.so.1",
                "libNDL_directmedia.so.1",
            ] {
                if let Ok(c) = CString::new(path) {
                    media_lib = dlopen(c.as_ptr(), 1);
                    if !media_lib.is_null() {
                        break;
                    }
                }
            }

            if acb_lib.is_null() && media_lib.is_null() {
                return None;
            }

            macro_rules! opt_sym {
                ($lib:expr, $name:expr, $ty:ty) => {{
                    if $lib.is_null() {
                        None
                    } else if let Ok(cs) = CString::new($name) {
                        let p = dlsym($lib, cs.as_ptr());
                        if p.is_null() {
                            None
                        } else {
                            Some(std::mem::transmute::<*mut c_void, $ty>(p))
                        }
                    } else {
                        None
                    }
                }};
            }

            let mut acb_id: c_long = 0;
            let acb_create = opt_sym!(acb_lib, "AcbAPI_create", AcbCreateFn);
            let acb_init = opt_sym!(acb_lib, "AcbAPI_initialize", AcbInitFn);
            let acb_set_win = opt_sym!(acb_lib, "AcbAPI_setDisplayWindow", AcbSetDisplayWinFn);
            let acb_set_state = opt_sym!(acb_lib, "AcbAPI_setState", AcbSetStateFn);
            let acb_destroy = opt_sym!(acb_lib, "AcbAPI_destroy", AcbDestroyFn);

            if let Some(create) = acb_create {
                acb_id = create();
                if acb_id > 0 {
                    if let (Some(init), Ok(app_id)) = (acb_init, CString::new("org.rusttwitch.app"))
                    {
                        let _ = init(acb_id, 0, app_id.as_ptr(), std::ptr::null());
                    }
                    if let Some(set_win) = acb_set_win {
                        let mut task_id: c_long = 0;
                        let _ = set_win(acb_id, 0, 0, 1920, 1080, 1, &mut task_id);
                    }
                }
            }

            if let (Some(ndl_init), Ok(app_id)) = (
                opt_sym!(media_lib, "NDL_DirectMediaInit", NdlInitFn),
                CString::new("org.rusttwitch.app"),
            ) {
                let _ = ndl_init(app_id.as_ptr());
            }

            Some(WebOsHardwareHandles {
                _acb_lib: acb_lib,
                _media_lib: media_lib,
                acb_id,
                acb_set_state,
                acb_destroy,
                ndl_load: opt_sym!(media_lib, "NDL_DirectMediaLoad", NdlLoadFn),
                ndl_play: opt_sym!(media_lib, "NDL_DirectMediaPlay", NdlPlayFn),
                ndl_pause: opt_sym!(media_lib, "NDL_DirectMediaPause", NdlPauseFn),
                ndl_feed: opt_sym!(media_lib, "NDL_DirectMediaFeed", NdlFeedFn),
                ndl_unload: opt_sym!(media_lib, "NDL_DirectMediaUnload", NdlUnloadFn),
            })
        }
    }

    pub fn backend(&self) -> StarfishBackend {
        self.backend
    }

    pub fn state(&self) -> PlaybackState {
        self.state
    }

    pub fn telemetry(&self) -> StarfishTelemetry {
        self.telemetry
    }

    pub fn load(&mut self, width: u32, height: u32, sample_rate: u32) -> Result<(), String> {
        let manifest = build_starfish_load_json(width.max(320), height.max(180), sample_rate);
        self.telemetry = StarfishTelemetry::default();
        self.state = PlaybackState::Buffering;
        if let Some(ref hw) = self.hw {
            if let (Some(ndl_load), Ok(c_json)) = (hw.ndl_load, CString::new(manifest)) {
                let rc = unsafe { ndl_load(c_json.as_ptr()) };
                if rc != 0 {
                    return Err(format!("NDL_DirectMediaLoad failed with rc={rc}"));
                }
            }
            if let Some(ndl_play) = hw.ndl_play {
                let _ = unsafe { ndl_play() };
            }
            if let Some(set_state) = hw.acb_set_state
                && hw.acb_id > 0
            {
                let mut task_id: c_long = 0;
                let _ = unsafe { set_state(hw.acb_id, 1, 1, &mut task_id) };
            }
        }
        self.state = PlaybackState::Playing;
        Ok(())
    }

    pub fn feed_es(&mut self, data: &[u8], pts_ns: u64, is_video: bool) {
        if data.is_empty() {
            return;
        }
        if let Some(ref hw) = self.hw
            && let Some(ndl_feed) = hw.ndl_feed
        {
            let es_type: c_int = if is_video { 1 } else { 2 };
            let _ = unsafe { ndl_feed(data.as_ptr(), data.len() as c_uint, pts_ns, es_type) };
        }
        if is_video {
            self.telemetry.video_frames_fed = self.telemetry.video_frames_fed.saturating_add(1);
        } else {
            self.telemetry.audio_frames_fed = self.telemetry.audio_frames_fed.saturating_add(1);
        }
        self.telemetry.bytes_fed = self.telemetry.bytes_fed.saturating_add(data.len() as u64);
        self.telemetry.last_pts_ns = pts_ns;
        if self.state == PlaybackState::Buffering {
            self.state = PlaybackState::Playing;
        }
    }

    pub fn set_paused(&mut self, paused: bool) {
        if let Some(ref hw) = self.hw {
            if paused {
                if let Some(f) = hw.ndl_pause {
                    let _ = unsafe { f() };
                }
            } else if let Some(f) = hw.ndl_play {
                let _ = unsafe { f() };
            }
        }
        self.state = if paused {
            PlaybackState::Paused
        } else {
            PlaybackState::Playing
        };
    }

    pub fn unload(&mut self) {
        if let Some(ref hw) = self.hw
            && let Some(f) = hw.ndl_unload
        {
            let _ = unsafe { f() };
        }
        self.state = PlaybackState::Stopped;
    }
}

impl Drop for StarfishPlayer {
    fn drop(&mut self) {
        self.unload();
        if let Some(ref hw) = self.hw
            && let Some(destroy) = hw.acb_destroy
            && hw.acb_id > 0
        {
            let _ = unsafe { destroy(hw.acb_id) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_preview_starfish_lifecycle_tracks_telemetry() {
        let mut player = StarfishPlayer::open(false);
        assert_eq!(player.backend(), StarfishBackend::DesktopPreview);
        player.load(1280, 720, 48_000).unwrap();
        assert_eq!(player.state(), PlaybackState::Playing);
        player.feed_es(&[0, 0, 0, 1, 0x65], 1_000_000, true);
        player.feed_es(&[0xFF, 0xF1, 0x50], 1_020_000, false);
        assert_eq!(player.telemetry().video_frames_fed, 1);
        assert_eq!(player.telemetry().audio_frames_fed, 1);
        assert_eq!(player.telemetry().bytes_fed, 8);
        player.set_paused(true);
        assert_eq!(player.state(), PlaybackState::Paused);
        player.unload();
        assert_eq!(player.state(), PlaybackState::Stopped);
    }
}

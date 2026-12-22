//! Proven LG webOS 3.5 `StarfishMediaAPIs` (`libplayerAPIs.so.1`) + `AcbAPI` (`libAcbAPI.so.1`)
//! `BUFFERSTREAM` hardware H.264/AAC playback session.
//!
//! Ported 1:1 from `Dizhuen/RustTube` (`crates/rusttube-webos/src/starfish.rs`):
//! - Exact Itanium C++ mangled `_ZN17StarfishMediaAPIs*` symbols.
//! - Token-indexed callback registry (zero UAF on late native callbacks).
//! - Exact `{"args":[{"mediaTransportType":"BUFFERSTREAM",...}]}` JSON schema
//!   including LG's `"seperatedPTS": true` and `aacInfo.frequency` in kHz.
//! - Backpressure-aware `feed_packet` returning `Ok(false)` on `"BufferFull"` / `"Pending"`.
//! - Safe `Drop` waiting up to 2 s for `SF_EVENT_UNLOADED` before `AcbAPI_finalize` + `dtor`.

use std::ffi::{c_void, CStr, CString};
use std::os::raw::{c_char, c_int, c_long};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rusttwitch_core::error::{Error, Result};
use rusttwitch_core::logger;

const RTLD_LAZY: c_int = 1;

const SF_EVENT_FRAME_READY: c_int = 0x00;
const SF_EVENT_ERROR: c_int = 0x12;
const SF_EVENT_ERROR_TEXT: c_int = 0x13;
const SF_EVENT_PRELOAD_COMPLETED: c_int = 0x15;
const SF_EVENT_LOADED: c_int = 0x16;
const SF_EVENT_UNLOADED: c_int = 0x17;
const SF_EVENT_PLAYING: c_int = 0x1a;
const SF_EVENT_PAUSED: c_int = 0x1b;
const SF_EVENT_END_OF_STREAM: c_int = 0x1c;
const SF_EVENT_DROPPED_FRAME: c_int = 0x30;

const ACB_APP_FOREGROUND: c_long = 1;
const ACB_APP_BACKGROUND: c_long = 2;
const ACB_PLAY_UNLOADED: c_long = 0;
const ACB_PLAY_LOADED: c_long = 1;
const ACB_PLAY_PLAYING: c_long = 2;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[repr(C, align(16))]
struct StarfishStorage {
    _data: [u8; 4096],
}

#[repr(C)]
struct ModernStdString {
    ptr: *mut c_char,
    len: usize,
    inline_or_cap: [usize; 4],
}

#[repr(C)]
struct LegacyStdString {
    ptr: *mut c_char,
}

type SfCallbackWithData = unsafe extern "C" fn(c_int, i64, *const c_char, *mut c_void);
type SfCallbackLegacy = unsafe extern "C" fn(c_int, i64, *const c_char);
type AcbCallback = unsafe extern "C" fn(c_long, c_long, c_long, c_long, c_long, *const c_char);

type CtorUidFn = unsafe extern "C" fn(*mut c_void, *const c_char);
type CtorVoidFn = unsafe extern "C" fn(*mut c_void);
type DtorFn = unsafe extern "C" fn(*mut c_void);
type GetMediaIdFn = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type LoadWithDataFn =
    unsafe extern "C" fn(*mut c_void, *const c_char, SfCallbackWithData, *mut c_void) -> bool;
type LoadLegacyFn = unsafe extern "C" fn(*mut c_void, *const c_char, SfCallbackLegacy) -> bool;
type FeedModernFn = unsafe extern "C" fn(*mut ModernStdString, *mut c_void, *const c_char);
type FeedLegacyFn = unsafe extern "C" fn(*mut LegacyStdString, *mut c_void, *const c_char);
type DtorModernStrFn = unsafe extern "C" fn(*mut ModernStdString);
type DtorLegacyStrFn = unsafe extern "C" fn(*mut LegacyStdString);
type SimpleBoolFn = unsafe extern "C" fn(*mut c_void) -> bool;
type SetVolumeFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> bool;

type AcbCreateFn = unsafe extern "C" fn() -> c_long;
type AcbInitFn = unsafe extern "C" fn(c_long, c_int, *const c_char, AcbCallback) -> bool;
type AcbSetMediaIdFn = unsafe extern "C" fn(c_long, *const c_char) -> bool;
type AcbSetSinkTypeFn = unsafe extern "C" fn(c_long, c_int) -> bool;
type AcbSetMediaVideoDataFn = unsafe extern "C" fn(c_long, *const c_char, *mut c_long) -> c_int;
type AcbSetStateFn = unsafe extern "C" fn(c_long, c_long, c_long, *mut c_long) -> c_int;
type AcbSetDisplayWinFn =
    unsafe extern "C" fn(c_long, c_long, c_long, c_long, c_long, bool, *mut c_long) -> c_int;
type AcbFinalizeFn = unsafe extern "C" fn(c_long) -> c_int;
type AcbDestroyFn = unsafe extern "C" fn(c_long);

#[derive(Clone, Copy)]
struct StarfishFfi {
    ctor_uid: Option<CtorUidFn>,
    ctor_void: Option<CtorVoidFn>,
    dtor: DtorFn,
    get_media_id: Option<GetMediaIdFn>,
    load_with_data: Option<LoadWithDataFn>,
    load_legacy: Option<LoadLegacyFn>,
    feed_modern: Option<FeedModernFn>,
    feed_legacy: Option<FeedLegacyFn>,
    dtor_str_modern: Option<DtorModernStrFn>,
    dtor_str_legacy: Option<DtorLegacyStrFn>,
    notify_foreground: Option<SimpleBoolFn>,
    play: SimpleBoolFn,
    pause: SimpleBoolFn,
    unload: SimpleBoolFn,
    set_volume: Option<SetVolumeFn>,
}

#[derive(Clone, Copy)]
struct AcbFfi {
    create: AcbCreateFn,
    initialize: AcbInitFn,
    set_media_id: Option<AcbSetMediaIdFn>,
    set_sink_type: Option<AcbSetSinkTypeFn>,
    set_media_video_data: Option<AcbSetMediaVideoDataFn>,
    set_state: AcbSetStateFn,
    set_display_window: AcbSetDisplayWinFn,
    finalize: Option<AcbFinalizeFn>,
    destroy: AcbDestroyFn,
}

pub struct DecoderStatus {
    pub active: AtomicBool,
    pub loaded: AtomicU32,
    pub playing: AtomicU32,
    pub unloaded: AtomicU32,
    pub error_count: AtomicU32,
    pub last_frame_ns: AtomicI64,
    pub dropped_frames: AtomicU64,
}

impl Default for DecoderStatus {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(true),
            loaded: AtomicU32::new(0),
            playing: AtomicU32::new(0),
            unloaded: AtomicU32::new(0),
            error_count: AtomicU32::new(0),
            last_frame_ns: AtomicI64::new(-1),
            dropped_frames: AtomicU64::new(0),
        }
    }
}

static SF_NEXT_TOKEN: AtomicUsize = AtomicUsize::new(1);
static SF_CALLBACK_SLOTS: Mutex<Vec<(usize, Arc<DecoderStatus>)>> = Mutex::new(Vec::new());
static ACB_READY_ID: AtomicI64 = AtomicI64::new(-1);

fn register_status_slot(status: Arc<DecoderStatus>) -> usize {
    let tok = SF_NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut slots) = SF_CALLBACK_SLOTS.lock() {
        slots.push((tok, status));
    }
    tok
}

fn unregister_status_slot(token: usize, status: &DecoderStatus) {
    status.active.store(false, Ordering::SeqCst);
    if let Ok(mut slots) = SF_CALLBACK_SLOTS.lock() {
        slots.retain(|(t, _)| *t != token);
    }
}

fn dispatch_sf_event(status: &DecoderStatus, event: c_int, value: i64) {
    if !status.active.load(Ordering::Acquire) {
        return;
    }
    match event {
        SF_EVENT_FRAME_READY => {
            status.last_frame_ns.store(value, Ordering::Release);
        }
        SF_EVENT_DROPPED_FRAME => {
            status.dropped_frames.fetch_add(1, Ordering::Relaxed);
        }
        SF_EVENT_LOADED | SF_EVENT_PRELOAD_COMPLETED => {
            status.loaded.store(1, Ordering::Release);
        }
        SF_EVENT_PLAYING => {
            status.playing.store(1, Ordering::Release);
        }
        SF_EVENT_PAUSED => {
            status.playing.store(0, Ordering::Release);
        }
        SF_EVENT_UNLOADED => {
            status.unloaded.store(1, Ordering::Release);
        }
        SF_EVENT_ERROR | SF_EVENT_ERROR_TEXT => {
            status.error_count.fetch_add(1, Ordering::Relaxed);
        }
        SF_EVENT_END_OF_STREAM => {}
        _ => {}
    }
}

unsafe extern "C" fn sf_cb_with_data(
    event: c_int,
    value: i64,
    _info: *const c_char,
    user_data: *mut c_void,
) {
    let token = user_data as usize;
    let status = SF_CALLBACK_SLOTS
        .lock()
        .ok()
        .and_then(|s| s.iter().find(|(t, _)| *t == token).map(|(_, st)| Arc::clone(st)));
    if let Some(st) = status {
        dispatch_sf_event(&st, event, value);
    }
}

unsafe extern "C" fn sf_cb_legacy(event: c_int, value: i64, _info: *const c_char) {
    let status = SF_CALLBACK_SLOTS
        .lock()
        .ok()
        .and_then(|s| s.last().map(|(_, st)| Arc::clone(st)));
    if let Some(st) = status {
        dispatch_sf_event(&st, event, value);
    }
}

unsafe extern "C" fn acb_display_callback(
    acb_id: c_long,
    _task_id: c_long,
    event: c_long,
    app_state: c_long,
    play_state: c_long,
    _reply: *const c_char,
) {
    if event == 1 && app_state == ACB_APP_FOREGROUND && play_state == ACB_PLAY_LOADED {
        #[allow(clippy::unnecessary_cast)]
        ACB_READY_ID.store(acb_id as i64, Ordering::Release);
    }
}

unsafe fn find_sym<T>(handle: *mut c_void, name: &str) -> Option<T> {
    let c = CString::new(name).ok()?;
    let mut p = dlsym(handle, c.as_ptr());
    if p.is_null() {
        p = dlsym(ptr::null_mut(), c.as_ptr());
    }
    if p.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&p))
    }
}

fn load_starfish_ffi() -> Option<StarfishFfi> {
    let libs = [
        "libplayerAPIs.so.1",
        "libplayerAPIs.so",
        "libstarfish-media-pipeline.so.1",
    ];
    let mut handle = ptr::null_mut();
    for lib in &libs {
        if let Ok(c) = CString::new(*lib) {
            let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
            if !h.is_null() {
                handle = h;
                break;
            }
        }
    }
    if handle.is_null() {
        return None;
    }
    unsafe {
        let ctor_uid = find_sym(handle, "_ZN17StarfishMediaAPIsC1EPKc");
        let ctor_void = find_sym(handle, "_ZN17StarfishMediaAPIsC1Ev");
        if ctor_uid.is_none() && ctor_void.is_none() {
            return None;
        }
        let feed_modern = find_sym(handle, "_ZN17StarfishMediaAPIs4FeedB5cxx11EPKc");
        let feed_legacy = find_sym(handle, "_ZN17StarfishMediaAPIs4FeedEPKc");
        if feed_modern.is_none() && feed_legacy.is_none() {
            return None;
        }
        Some(StarfishFfi {
            ctor_uid,
            ctor_void,
            dtor: find_sym(handle, "_ZN17StarfishMediaAPIsD1Ev")?,
            get_media_id: find_sym(handle, "_ZN17StarfishMediaAPIs10getMediaIDEv"),
            load_with_data: find_sym(handle, "_ZN17StarfishMediaAPIs4LoadEPKcPFvixS1_PvES2_"),
            load_legacy: find_sym(handle, "_ZN17StarfishMediaAPIs4LoadEPKcPFvixS1_E"),
            feed_modern,
            feed_legacy,
            dtor_str_modern: find_sym(
                handle,
                "_ZNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEED1Ev",
            ),
            dtor_str_legacy: find_sym(handle, "_ZNSsD1Ev"),
            notify_foreground: find_sym(handle, "_ZN17StarfishMediaAPIs16notifyForegroundEv"),
            play: find_sym(handle, "_ZN17StarfishMediaAPIs4PlayEv")?,
            pause: find_sym(handle, "_ZN17StarfishMediaAPIs5PauseEv")?,
            unload: find_sym(handle, "_ZN17StarfishMediaAPIs6UnloadEv")?,
            set_volume: find_sym(handle, "_ZN17StarfishMediaAPIs9setVolumeEPKc"),
        })
    }
}

fn load_acb_ffi() -> Option<AcbFfi> {
    let c = CString::new("libAcbAPI.so.1").ok()?;
    let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
    if h.is_null() {
        return None;
    }
    unsafe {
        Some(AcbFfi {
            create: find_sym(h, "AcbAPI_create")?,
            initialize: find_sym(h, "AcbAPI_initialize")?,
            set_media_id: find_sym(h, "AcbAPI_setMediaId"),
            set_sink_type: find_sym(h, "AcbAPI_setSinkType"),
            set_media_video_data: find_sym(h, "AcbAPI_setMediaVideoData"),
            set_state: find_sym(h, "AcbAPI_setState")?,
            set_display_window: find_sym(h, "AcbAPI_setDisplayWindow")?,
            finalize: find_sym(h, "AcbAPI_finalize"),
            destroy: find_sym(h, "AcbAPI_destroy")?,
        })
    }
}

/// Builds the exact proven LG webOS 3.5 `BUFFERSTREAM` load JSON payload.
pub fn build_starfish_load_json(
    app_id: &str,
    width: u32,
    height: u32,
    fps: f32,
    audio_rate_hz: u32,
    audio_channels: u32,
) -> String {
    let w = width.max(640);
    let h = height.max(360);
    let fps_val = fps.clamp(24.0, 60.0);
    let freq_khz = (audio_rate_hz.clamp(8_000, 96_000) as f64) / 1000.0;
    let ch = audio_channels.clamp(1, 6);
    format!(
        r#"{{"args":[{{"mediaTransportType":"BUFFERSTREAM","option":{{"appId":"{app_id}","queryPosition":false,"seekMode":"keep-rate","transmission":{{"trickType":"client-side"}},"externalStreamingInfo":{{"contents":{{"format":"RAW","provider":"Chrome","codec":{{"video":"H264","audio":"AAC"}},"esInfo":{{"pauseAtDecodeTime":false,"seperatedPTS":true,"ptsToDecode":0,"videoWidth":{w},"videoHeight":{h},"videoFpsValue":{fps_val:.2},"videoFpsScale":1.0}},"aacInfo":{{"channels":{ch},"format":"adts","frequency":{freq_khz:.1},"profile":2.0}}}},"restartStreaming":false,"totalStreamSize":256.0,"bufferingCtrInfo":{{"preBufferByte":0,"bufferMinLevel":0,"bufferMaxLevel":0,"qBufferLevelAudio":0,"qBufferLevelVideo":0,"srcBufferLevelAudio":{{"minimum":1024,"maximum":1048576}},"srcBufferLevelVideo":{{"minimum":1024,"maximum":8388608}}}}}},"adaptiveStreaming":{{"audioOnly":false,"maxWidth":{w},"maxHeight":{h},"maxFrameRate":{fps_val:.0}}}}}}}]}}"#
    )
}

/// Clamps and aligns an ACB display window rectangle to even pixels inside the 1280x720
/// LG webOS 3.5 video plane. Passing coordinates outside 1280x720 with `fullScreen=false`
/// causes webOS 3.5 VOM to blank the video plane while audio keeps playing.
fn normalize_acb_rect(x: i32, y: i32, w: i32, h: i32) -> (i32, i32, i32, i32, bool) {
    if x <= 0 && y <= 0 && w >= 1280 && h >= 720 {
        return (0, 0, 1280, 720, true);
    }
    let mut x0 = x.clamp(0, 1276) & !1;
    let mut y0 = y.clamp(0, 716) & !1;
    let mut x1 = (x + w).clamp(x0 + 320, 1280);
    let mut y1 = (y + h).clamp(y0 + 180, 720);
    if (x1 & 1) != 0 {
        x1 = (x1 - 1).max(x0 + 2);
    }
    if (y1 & 1) != 0 {
        y1 = (y1 - 1).max(y0 + 2);
    }
    if x0 == 0 && y0 == 0 && x1 >= 1280 && y1 >= 720 {
        return (0, 0, 1280, 720, true);
    }
    x0 = x0.min(1278);
    y0 = y0.min(718);
    (x0, y0, (x1 - x0).max(320), (y1 - y0).max(180), false)
}

/// Active LG webOS 3.5 Starfish hardware decoding session.
pub struct StarfishSession {
    sf: StarfishFfi,
    acb: Option<AcbFfi>,
    acb_id: c_long,
    storage: Box<StarfishStorage>,
    status: Arc<DecoderStatus>,
    cb_token: usize,
    media_id: String,
    width: u32,
    height: u32,
    fps: f32,
    area: (i32, i32, i32, i32),
    acb_loaded_sent: bool,
    acb_playing_sent: bool,
    feed_buf: Vec<u8>,
}

unsafe impl Send for StarfishSession {}

impl StarfishSession {
    pub fn is_available() -> bool {
        load_starfish_ffi().is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open(
        app_id: &str,
        width: u32,
        height: u32,
        fps: f32,
        audio_rate_hz: u32,
        audio_channels: u32,
        area: (i32, i32, i32, i32),
    ) -> Result<Self> {
        let sf = load_starfish_ffi()
            .ok_or_else(|| Error::Platform("libplayerAPIs.so.1 not available".into()))?;
        let acb = load_acb_ffi();

        let mut storage = Box::new(StarfishStorage { _data: [0u8; 4096] });
        let obj = storage.as_mut() as *mut StarfishStorage as *mut c_void;

        unsafe {
            if let Some(ctor_uid) = sf.ctor_uid {
                ctor_uid(obj, ptr::null());
            } else if let Some(ctor_void) = sf.ctor_void {
                ctor_void(obj);
            }
        }

        let status = Arc::new(DecoderStatus::default());
        let cb_token = register_status_slot(Arc::clone(&status));

        let media_id = unsafe {
            sf.get_media_id
                .and_then(|f| {
                    let p = f(obj);
                    if p.is_null() {
                        None
                    } else {
                        Some(CStr::from_ptr(p).to_string_lossy().into_owned())
                    }
                })
                .unwrap_or_default()
        };

        let mut acb_id: c_long = -1;
        ACB_READY_ID.store(-1, Ordering::SeqCst);
        if let Some(a) = acb {
            unsafe {
                let id = (a.create)();
                if id >= 0 {
                    let app_c = CString::new(app_id).unwrap_or_else(|_| CString::new("org.rusttwitch.app").unwrap());
                    if (a.initialize)(id, 10, app_c.as_ptr(), acb_display_callback) {
                        acb_id = id;
                        if !media_id.is_empty() {
                            if let Some(set_mid) = a.set_media_id {
                                if let Ok(mid_c) = CString::new(media_id.as_str()) {
                                    let _ = set_mid(acb_id, mid_c.as_ptr());
                                }
                            }
                        }
                        let mut task: c_long = 0;
                        let _ = (a.set_display_window)(
                            acb_id,
                            0,
                            0,
                            1280,
                            720,
                            true,
                            &mut task,
                        );
                    } else {
                        (a.destroy)(id);
                    }
                }
            }
        }

        if let Some(fg) = sf.notify_foreground {
            unsafe {
                let _ = fg(obj);
            }
        }

        let payload = build_starfish_load_json(app_id, width, height, fps, audio_rate_hz, audio_channels);
        let payload_c = CString::new(payload).map_err(|e| Error::Platform(e.to_string()))?;
        let loaded_ok = unsafe {
            if let Some(load_wd) = sf.load_with_data {
                load_wd(obj, payload_c.as_ptr(), sf_cb_with_data, cb_token as *mut c_void)
            } else if let Some(load_leg) = sf.load_legacy {
                load_leg(obj, payload_c.as_ptr(), sf_cb_legacy)
            } else {
                false
            }
        };

        if !loaded_ok {
            unregister_status_slot(cb_token, &status);
            unsafe {
                (sf.dtor)(obj);
            }
            return Err(Error::Platform("StarfishMediaAPIs::Load returned false".into()));
        }

        logger::log_line(
            "INFO",
            "starfish",
            &format!("Starfish BUFFERSTREAM opened ({width}x{height}@{fps:.0} audio={audio_rate_hz}Hz/{audio_channels}ch)"),
        );

        Ok(Self {
            sf,
            acb,
            acb_id,
            storage,
            status,
            cb_token,
            media_id,
            width,
            height,
            fps,
            area,
            acb_loaded_sent: false,
            acb_playing_sent: false,
            feed_buf: Vec::with_capacity(128),
        })
    }

    pub fn poll_display(&mut self) {
        let a = match self.acb {
            Some(a) if self.acb_id >= 0 => a,
            _ => return,
        };
        if !self.acb_loaded_sent && self.status.loaded.load(Ordering::Acquire) == 1 {
            self.acb_loaded_sent = true;
            unsafe {
                if let Some(sink) = a.set_sink_type {
                    let _ = sink(self.acb_id, 0);
                }
                let mut task: c_long = 0;
                let _ = (a.set_state)(self.acb_id, ACB_APP_FOREGROUND, ACB_PLAY_LOADED, &mut task);
            }
        }
        if self.acb_loaded_sent
            && !self.acb_playing_sent
            && {
                #[allow(clippy::unnecessary_cast)]
                let id64 = self.acb_id as i64;
                ACB_READY_ID.load(Ordering::Acquire) == id64
            }
        {
            self.acb_playing_sent = true;
            unsafe {
                if let Some(set_meta) = a.set_media_video_data {
                    let meta = format!(
                        r#"{{"context":"{}","content":"movie","video":{{"width":{},"height":{},"frameRate":{:.0},"scanType":"VIDEO_PROGRESSIVE","path":"network"}}}}"#,
                        self.media_id, self.width.max(640), self.height.max(360), self.fps
                    );
                    if let Ok(meta_c) = CString::new(meta) {
                        let mut task: c_long = 0;
                        let _ = set_meta(self.acb_id, meta_c.as_ptr(), &mut task);
                    }
                }
                let mut task: c_long = 0;
                let _ = (a.set_state)(self.acb_id, ACB_APP_FOREGROUND, ACB_PLAY_PLAYING, &mut task);
                // Apply configured display plane (fullscreen or Side-by-Side in 1280x720 space) after PLAYING.
                let mut dtask: c_long = 0;
                let (ax, ay, aw, ah, fs) =
                    normalize_acb_rect(self.area.0, self.area.1, self.area.2, self.area.3);
                let _ = (a.set_display_window)(
                    self.acb_id,
                    ax as c_long,
                    ay as c_long,
                    aw as c_long,
                    ah as c_long,
                    fs,
                    &mut dtask,
                );
            }
        }
    }

    pub fn set_display_window(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.area = (x, y, w, h);
        if !self.acb_playing_sent {
            return;
        }
        if let Some(a) = self.acb {
            if self.acb_id >= 0 {
                let (ax, ay, aw, ah, fs) = normalize_acb_rect(x, y, w, h);
                let mut task: c_long = 0;
                unsafe {
                    let _ = (a.set_display_window)(
                        self.acb_id,
                        ax as c_long,
                        ay as c_long,
                        aw as c_long,
                        ah as c_long,
                        fs,
                        &mut task,
                    );
                }
            }
        }
    }

    /// Sets per-pipeline audio volume (0..=100) via `StarfishMediaAPIs::setVolume`.
    /// Returns `true` if the symbol is present on this firmware and was invoked.
    pub fn set_volume(&mut self, volume_pct: u8) -> bool {
        let Some(f) = self.sf.set_volume else {
            return false;
        };
        let v = volume_pct.min(100);
        let payload = format!(r#"{{"volume":{v}}}"#);
        let Ok(c) = CString::new(payload) else {
            return false;
        };
        let obj = self.storage.as_mut() as *mut StarfishStorage as *mut c_void;
        unsafe { f(obj, c.as_ptr()) }
    }

    /// Feeds one elementary-stream packet (`esData`: 1 = video, 2 = audio).
    /// Returns `Ok(true)` if accepted, `Ok(false)` on `"BufferFull"`/`"Pending"`.
    pub fn feed_packet(&mut self, data: &[u8], pts_ns: i64, is_video: bool) -> Result<bool> {
        use std::io::Write;
        if data.is_empty() {
            return Ok(true);
        }
        self.feed_buf.clear();
        let _ = write!(
            &mut self.feed_buf,
            r#"{{"bufferAddr":"0x{:x}","bufferSize":{},"pts":{},"esData":{}}}"#,
            data.as_ptr() as usize,
            data.len(),
            pts_ns.max(0),
            if is_video { 1 } else { 2 }
        );
        self.feed_buf.push(0);
        let c_ptr = self.feed_buf.as_ptr() as *const c_char;
        let obj = self.storage.as_mut() as *mut StarfishStorage as *mut c_void;

        fn classify_reply(bytes: &[u8]) -> Option<bool> {
            if bytes.windows(2).any(|w| w == b"Ok") {
                Some(true)
            } else if bytes.windows(10).any(|w| w == b"BufferFull")
                || bytes.windows(7).any(|w| w == b"Pending")
            {
                Some(false)
            } else {
                None
            }
        }

        unsafe {
            if let Some(feed) = self.sf.feed_modern {
                let mut out = ModernStdString {
                    ptr: ptr::null_mut(),
                    len: 0,
                    inline_or_cap: [0; 4],
                };
                feed(&mut out, obj, c_ptr);
                let res = if !out.ptr.is_null() {
                    let b = CStr::from_ptr(out.ptr).to_bytes();
                    match classify_reply(b) {
                        Some(ok) => Ok(ok),
                        None => Err(Error::Platform(format!(
                            "Starfish Feed error: {}",
                            String::from_utf8_lossy(b)
                        ))),
                    }
                } else {
                    Err(Error::Platform("Starfish Feed empty reply".into()))
                };
                if let Some(dtor) = self.sf.dtor_str_modern {
                    dtor(&mut out);
                }
                res
            } else if let Some(feed) = self.sf.feed_legacy {
                let mut out = LegacyStdString {
                    ptr: ptr::null_mut(),
                };
                feed(&mut out, obj, c_ptr);
                let res = if !out.ptr.is_null() {
                    let b = CStr::from_ptr(out.ptr).to_bytes();
                    match classify_reply(b) {
                        Some(ok) => Ok(ok),
                        None => Err(Error::Platform(format!(
                            "Starfish Feed error: {}",
                            String::from_utf8_lossy(b)
                        ))),
                    }
                } else {
                    Err(Error::Platform("Starfish Feed empty reply".into()))
                };
                if let Some(dtor) = self.sf.dtor_str_legacy {
                    dtor(&mut out);
                }
                res
            } else {
                Err(Error::Platform("missing Starfish Feed symbol".into()))
            }
        }
    }

    pub fn play(&mut self) -> bool {
        let obj = self.storage.as_mut() as *mut StarfishStorage as *mut c_void;
        unsafe { (self.sf.play)(obj) }
    }

    pub fn pause(&mut self) -> bool {
        let obj = self.storage.as_mut() as *mut StarfishStorage as *mut c_void;
        unsafe { (self.sf.pause)(obj) }
    }

    pub fn error_count(&self) -> u32 {
        self.status.error_count.load(Ordering::Relaxed)
    }

    pub fn last_frame_ns(&self) -> i64 {
        self.status.last_frame_ns.load(Ordering::Acquire)
    }

    pub fn dropped_frames(&self) -> u64 {
        self.status.dropped_frames.load(Ordering::Relaxed)
    }

    pub fn is_playing(&self) -> bool {
        self.status.playing.load(Ordering::Acquire) == 1
    }
}

impl Drop for StarfishSession {
    fn drop(&mut self) {
        let obj = self.storage.as_mut() as *mut StarfishStorage as *mut c_void;
        unsafe {
            let _ = (self.sf.unload)(obj);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.status.unloaded.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        if let Some(a) = self.acb {
            if self.acb_id >= 0 {
                let mut task: c_long = 0;
                unsafe {
                    let _ = (a.set_state)(
                        self.acb_id,
                        ACB_APP_BACKGROUND,
                        ACB_PLAY_UNLOADED,
                        &mut task,
                    );
                    if let Some(fin) = a.finalize {
                        let _ = fin(self.acb_id);
                    }
                    (a.destroy)(self.acb_id);
                }
            }
        }
        unregister_status_slot(self.cb_token, &self.status);
        unsafe {
            (self.sf.dtor)(obj);
        }
    }
}


/// Best-effort LG webOS Luna Service call (tries private `luna-send` first, then
/// `luna-send-pub -a org.rusttwitch.app` for sandboxed DevMode apps).
fn run_luna(uri: &str, payload: &str) -> Option<String> {
    for (bin, args) in [
        ("/usr/bin/luna-send", vec!["-n", "1", "-f", uri, payload]),
        (
            "/usr/bin/luna-send-pub",
            vec!["-n", "1", "-a", "org.rusttwitch.app", uri, payload],
        ),
    ] {
        if !std::path::Path::new(bin).exists() {
            continue;
        }
        if let Ok(out) = std::process::Command::new(bin).args(&args).output() {
            if let Ok(text) = String::from_utf8(out.stdout) {
                if text.contains("\"returnValue\":true")
                    || text.contains("\"returnValue\": true")
                {
                    return Some(text);
                }
            }
        }
    }
    None
}

fn extract_json_str_or_num(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = json.find(&needle)?;
    let rest = &json[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val = rest[colon + 1..].trim_start();
    if let Some(after_q) = val.strip_prefix('"') {
        let end = after_q.find('"')?;
        Some(after_q[..end].to_string())
    } else {
        let end = val
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
            .unwrap_or(val.len());
        if end == 0 {
            None
        } else {
            Some(val[..end].to_string())
        }
    }
}

#[derive(Clone, Debug)]
struct SavedTvPicture {
    color: String,
    color_temp: String,
    backlight: String,
    eye_comfort: String,
}

static SAVED_TV_PICTURE: std::sync::Mutex<Option<SavedTvPicture>> = std::sync::Mutex::new(None);

fn set_picture_settings(settings_json: &str) {
    let payload = format!(r#"{{"category":"picture","settings":{settings_json}}}"#);
    if run_luna("luna://com.webos.settingsservice/setSystemSettings", &payload).is_some() {
        return;
    }
    let _ = run_luna("luna://com.webos.service.settings/setSystemSettings", &payload);
}

/// Applies genuine hardware TV picture settings on LG webOS 3.5 so Sleep Mode color
/// filters (true 0-saturation B&W, Warm W40/W50, RedShift, Warm B&W) and backlight dimming
/// transform the Starfish hardware video plane itself — saving & restoring the user's exact
/// original TV picture settings when Sleep Mode turns off or the app exits.
pub fn webos_apply_sleep_picture(active: bool, color_mode: i32, dim_pct: u8) {
    if !std::path::Path::new("/usr/bin/luna-send").exists()
        && !std::path::Path::new("/usr/bin/luna-send-pub").exists()
    {
        return;
    }

    if !active {
        let saved = SAVED_TV_PICTURE.lock().ok().and_then(|mut g| g.take());
        if let Some(orig) = saved {
            let mut parts = Vec::new();
            parts.push(format!(r#""color":"{}""#, orig.color));
            if !orig.color_temp.is_empty() {
                parts.push(format!(r#""colorTemperature":"{}""#, orig.color_temp));
            }
            if !orig.backlight.is_empty() {
                parts.push(format!(r#""backlight":"{}""#, orig.backlight));
            }
            if !orig.eye_comfort.is_empty() {
                parts.push(format!(r#""eyeComfortMode":"{}""#, orig.eye_comfort));
            }
            set_picture_settings(&format!("{{{}}}", parts.join(",")));
        }
        return;
    }

    let orig = {
        let mut guard = match SAVED_TV_PICTURE.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if guard.is_none() {
            let q = r#"{"category":"picture","keys":["color","colorTemperature","backlight","eyeComfortMode"]}"#;
            let reply = run_luna("luna://com.webos.settingsservice/getSystemSettings", q)
                .or_else(|| run_luna("luna://com.webos.service.settings/getSystemSettings", q));
            let snap = if let Some(r) = reply {
                SavedTvPicture {
                    color: extract_json_str_or_num(&r, "color").unwrap_or_else(|| "50".into()),
                    color_temp: extract_json_str_or_num(&r, "colorTemperature")
                        .unwrap_or_else(|| "0".into()),
                    backlight: extract_json_str_or_num(&r, "backlight")
                        .unwrap_or_else(|| "80".into()),
                    eye_comfort: extract_json_str_or_num(&r, "eyeComfortMode")
                        .unwrap_or_else(|| "off".into()),
                }
            } else {
                SavedTvPicture {
                    color: "50".into(),
                    color_temp: "0".into(),
                    backlight: "80".into(),
                    eye_comfort: "off".into(),
                }
            };
            *guard = Some(snap);
        }
        guard.clone().unwrap()
    };

    let (color_val, temp_val, eye_val) = match color_mode {
        1 => ("42".to_string(), "W40".to_string(), "on".to_string()),
        2 => ("30".to_string(), "W50".to_string(), "on".to_string()),
        3 => ("0".to_string(), orig.color_temp.clone(), "off".to_string()),
        4 => ("0".to_string(), "W50".to_string(), "on".to_string()),
        _ => (
            orig.color.clone(),
            orig.color_temp.clone(),
            orig.eye_comfort.clone(),
        ),
    };

    let orig_bl: i32 = orig.backlight.parse().unwrap_or(80).clamp(0, 100);
    let target_bl = ((orig_bl * (100 - dim_pct.min(100) as i32)) / 100).clamp(0, 100);

    let settings = format!(
        r#"{{"color":"{color_val}","colorTemperature":"{temp_val}","backlight":"{target_bl}","eyeComfortMode":"{eye_val}"}}"#
    );
    set_picture_settings(&settings);
}

/// Enforces a hard TV speaker/headphone volume ceiling on LG webOS via `com.webos.audio`.
pub fn webos_enforce_volume_cap(cap_pct: u8) {
    let cap = cap_pct.min(100) as i32;
    let Some(reply) = run_luna("luna://com.webos.audio/getVolume", "{}") else {
        return;
    };
    if let Some(cur_str) = extract_json_str_or_num(&reply, "volume") {
        if let Ok(cur) = cur_str.parse::<i32>() {
            if cur > cap {
                let _ = run_luna(
                    "luna://com.webos.audio/setVolume",
                    &format!(r#"{{"volume":{cap}}}"#),
                );
            }
        }
    }
}

/// Best-effort LG webOS TV screen-off on sleep timer expiry.
pub fn webos_turn_off_screen() {
    if run_luna(
        "luna://com.webos.service.tvpower/power/turnOffScreen",
        r#"{"standbyMode":"active"}"#,
    )
    .is_none()
    {
        set_picture_settings(r#"{"energySaving":"screen_off"}"#);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_json_matches_webos_35_schema() {
        let j = build_starfish_load_json("org.rusttwitch.app", 1280, 720, 60.0, 48_000, 2);
        assert!(j.starts_with(r#"{"args":[{"mediaTransportType":"BUFFERSTREAM""#));
        assert!(j.contains(r#""seperatedPTS":true"#));
        assert!(j.contains(r#""format":"adts""#));
        assert!(j.contains(r#""frequency":48.0"#));
    }

    #[test]
    fn normalizes_acb_display_window_to_even_720p_bounds() {
        assert_eq!(normalize_acb_rect(0, 0, 1280, 720), (0, 0, 1280, 720, true));
        assert_eq!(normalize_acb_rect(0, 94, 944, 532), (0, 94, 944, 532, false));
        let (x, y, w, h, fs) = normalize_acb_rect(1, 95, 945, 531);
        assert!(!fs);
        assert_eq!(x % 2, 0);
        assert_eq!(y % 2, 0);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
        assert!(x + w <= 1280 && y + h <= 720);
    }
}

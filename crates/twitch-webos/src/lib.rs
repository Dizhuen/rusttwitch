#[cfg(unix)]
pub mod gles2_renderer;
#[cfg(unix)]
pub use gles2_renderer::{GetProcAddrFn, Gles2Renderer, GpuRenderStats};
#[cfg(unix)]
pub mod starfish;
#[cfg(unix)]
pub use starfish::{PlaybackState, StarfishBackend, StarfishPlayer, StarfishTelemetry};

use serde_json::json;
use std::ffi::{CStr, CString, c_void};
use std::os::raw::{c_char, c_float, c_int, c_uint};

/// LG webOS 3.5 Back button scancode (RFD 0001 C5 & RFD 0003 P3-C5).
pub const WEBOS_SCANCODE_BACK: i32 = 482;

/// Strict SDL2 `dlopen` search order: system webOS SDL2 first.
pub fn sdl2_candidate_paths() -> [&'static str; 4] {
    [
        "/usr/lib/libSDL2-2.0.so.0",
        "./lib/libSDL2-2.0.so.0",
        "libSDL2-2.0.so.0",
        "libSDL2.so",
    ]
}

/// Builds Starfish `BUFFERSTREAM` load JSON manifest for hardware H.264/AAC decode (RFD 0001 C4).
pub fn build_starfish_load_json(width: u32, height: u32, sample_rate: u32) -> String {
    json!({
        "mediaTransportType": "BUFFERSTREAM",
        "option": {
            "appId": "org.rusttwitch.app",
            "windowId": "_Window_Id_1",
            "externalStreamingInfo": {
                "contents": {
                    "codec": {
                        "video": "H264",
                        "audio": "AAC"
                    },
                    "esInfo": {
                        "videoWidth": width,
                        "videoHeight": height,
                        "audioSampleRate": sample_rate
                    }
                }
            }
        }
    })
    .to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKey {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    PlayPause,
    Play,
    Pause,
    Stop,
    Rewind,
    FastForward,
    Red,
    Green,
    Yellow,
    Blue,
    ChannelUp,
    ChannelDown,
    Digit(u8),
    Info,
    Menu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    Quit,
    Key(RemoteKey),
    KeyRepeat(RemoteKey),
    KeyUp(RemoteKey),
    Background,
    Foreground,
    PointerClick { x: i32, y: i32 },
    Wheel { dy: i32 },
}

pub mod keymap {
    use super::{PlatformEvent, RemoteKey};

    pub const WEBOS_KEY_BACK: i32 = 461;
    pub const WEBOS_KEY_RED: i32 = 403;
    pub const WEBOS_KEY_PLAY: i32 = 415;
    pub const WEBOS_KEY_EXIT: i32 = 1001;

    pub fn is_exit_keycode(sym: i32, webos_runtime: bool) -> bool {
        sym == WEBOS_KEY_EXIT
            || sym == 0x4000_010F
            || sym == 0x4000_010D
            || (webos_runtime && sym == 27)
    }

    pub fn is_exit_scancode(scancode: i32, webos_runtime: bool) -> bool {
        scancode == WEBOS_KEY_EXIT || (webos_runtime && scancode == 41)
    }

    pub fn decode_sdl_keydown_event(raw: &[u8; 64], webos_abi: bool) -> Option<PlatformEvent> {
        let sc_webos = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
        let sym_webos = i32::from_ne_bytes([raw[24], raw[25], raw[26], raw[27]]);
        let sc_std = i32::from_ne_bytes([raw[16], raw[17], raw[18], raw[19]]);
        let sym_std = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
        let looks_like_webos_abi = raw[16] == 1 && raw[18] == 0 && raw[19] == 0;
        let is_webos = webos_abi || looks_like_webos_abi;
        if is_webos {
            if is_exit_keycode(sym_webos, is_webos) || is_exit_scancode(sc_webos, is_webos) {
                return Some(PlatformEvent::Quit);
            }
            if let Some(k) = map_sdl_keycode(sym_webos).or_else(|| map_sdl_scancode(sc_webos)) {
                return Some(if raw[17] != 0 {
                    PlatformEvent::KeyRepeat(k)
                } else {
                    PlatformEvent::Key(k)
                });
            }
        }
        if is_exit_keycode(sym_std, is_webos) || is_exit_scancode(sc_std, is_webos) {
            return Some(PlatformEvent::Quit);
        }
        map_sdl_keycode(sym_std)
            .or_else(|| map_sdl_scancode(sc_std))
            .map(|k| {
                if raw[13] != 0 {
                    PlatformEvent::KeyRepeat(k)
                } else {
                    PlatformEvent::Key(k)
                }
            })
    }

    pub fn map_sdl_keycode(sym: i32) -> Option<RemoteKey> {
        match sym {
            0x4000_0052 => Some(RemoteKey::Up),
            0x4000_0051 => Some(RemoteKey::Down),
            0x4000_0050 => Some(RemoteKey::Left),
            0x4000_004F => Some(RemoteKey::Right),
            13 | 0x4000_0058 | 0x4000_0077 => Some(RemoteKey::Ok),
            27 | 8 | 0x4000_010E | 0x4000_01E2 | 0x4000_01CD | WEBOS_KEY_BACK => {
                Some(RemoteKey::Back)
            }
            32 | 0x4000_0105 => Some(RemoteKey::PlayPause),
            WEBOS_KEY_PLAY => Some(RemoteKey::Play),
            19 | 0x4000_0048 => Some(RemoteKey::Pause),
            413 | 0x4000_0104 => Some(RemoteKey::Stop),
            412 | 0x4000_0103 | 0x4000_011E => Some(RemoteKey::Rewind),
            417 | 0x4000_0102 | 0x4000_011F => Some(RemoteKey::FastForward),
            WEBOS_KEY_RED | 0x4000_01E6 => Some(RemoteKey::Red),
            404 | 0x4000_01E7 => Some(RemoteKey::Green),
            405 | 0x4000_01E8 => Some(RemoteKey::Yellow),
            406 | 0x4000_01E9 => Some(RemoteKey::Blue),
            427 | 0x4000_01E0 | 0x4000_004B => Some(RemoteKey::ChannelUp),
            428 | 0x4000_01E1 | 0x4000_004E => Some(RemoteKey::ChannelDown),
            48..=57 => Some(RemoteKey::Digit((sym - 48) as u8)),
            0x4000_0062 => Some(RemoteKey::Digit(0)),
            0x4000_0059..=0x4000_0061 => Some(RemoteKey::Digit((sym - 0x4000_0059 + 1) as u8)),
            457 | 0x4000_0075 | 105 => Some(RemoteKey::Info),
            409 | 0x4000_0076 | 109 => Some(RemoteKey::Menu),
            _ => None,
        }
    }

    pub fn map_sdl_scancode(scancode: i32) -> Option<RemoteKey> {
        match scancode {
            82 => Some(RemoteKey::Up),
            81 => Some(RemoteKey::Down),
            80 => Some(RemoteKey::Left),
            79 => Some(RemoteKey::Right),
            40 | 88 | 119 => Some(RemoteKey::Ok),
            41 | 42 | 270 | 374 | 461 | 482 | 505 => Some(RemoteKey::Back),
            44 | 261 => Some(RemoteKey::PlayPause),
            72 => Some(RemoteKey::Pause),
            260 => Some(RemoteKey::Stop),
            259 | 286 => Some(RemoteKey::Rewind),
            258 | 287 => Some(RemoteKey::FastForward),
            486 => Some(RemoteKey::Red),
            487 => Some(RemoteKey::Green),
            488 => Some(RemoteKey::Yellow),
            489 => Some(RemoteKey::Blue),
            480 | 75 => Some(RemoteKey::ChannelUp),
            481 | 78 => Some(RemoteKey::ChannelDown),
            30..=38 => Some(RemoteKey::Digit((scancode - 29) as u8)),
            39 | 98 => Some(RemoteKey::Digit(0)),
            89..=97 => Some(RemoteKey::Digit((scancode - 88) as u8)),
            117 | 457 => Some(RemoteKey::Info),
            118 | 409 => Some(RemoteKey::Menu),
            _ => None,
        }
    }

    pub fn decode_sdl_key_with_repeat(
        raw: &[u8; 64],
        webos_abi: bool,
    ) -> Option<(RemoteKey, bool)> {
        let sc_webos = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
        let sym_webos = i32::from_ne_bytes([raw[24], raw[25], raw[26], raw[27]]);
        let sc_std = i32::from_ne_bytes([raw[16], raw[17], raw[18], raw[19]]);
        let sym_std = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);

        let looks_like_webos_abi = (raw[16] == 1 || raw[16] == 0)
            && raw[18] == 0
            && raw[19] == 0
            && (raw[24] != 0 || raw[20] != 0);
        if (webos_abi || looks_like_webos_abi)
            && let Some(k) = map_sdl_keycode(sym_webos).or_else(|| map_sdl_scancode(sc_webos))
        {
            return Some((k, raw[17] != 0));
        }
        map_sdl_keycode(sym_std)
            .or_else(|| map_sdl_scancode(sc_std))
            .map(|k| (k, raw[13] != 0))
    }

    pub fn decode_sdl_keydown(raw: &[u8; 64], webos_abi: bool) -> Option<RemoteKey> {
        decode_sdl_key_with_repeat(raw, webos_abi).map(|(k, _)| k)
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn setenv(name: *const c_char, value: *const c_char, overwrite: c_int) -> c_int;
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

#[repr(C)]
union SdlEventRaw {
    event_type: u32,
    raw: [u8; 64],
}

pub fn is_webos_runtime() -> bool {
    use std::sync::atomic::{AtomicU8, Ordering};
    static CACHED: AtomicU8 = AtomicU8::new(0);
    match CACHED.load(Ordering::Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    let detected = std::path::Path::new("/usr/lib/libNDL_directmedia.so.1").exists()
        || std::path::Path::new("/usr/lib/libstarfish.so").exists()
        || std::path::Path::new("/usr/lib/libstarfish.so.1").exists()
        || std::path::Path::new("/etc/palm-build-info").exists()
        || std::path::Path::new("/usr/lib/libPmLogLib.so.3").exists()
        || std::env::var("WEBOS_APP_ID").is_ok()
        || std::env::var("APPID").is_ok();
    CACHED.store(if detected { 2 } else { 1 }, Ordering::Relaxed);
    detected
}

pub struct WebOsWindow {
    _lib: *mut c_void,
    window: *mut c_void,
    gl_ctx: *mut c_void,
    poll_event_fn: unsafe extern "C" fn(*mut SdlEventRaw) -> c_int,
    wait_event_timeout_fn: Option<unsafe extern "C" fn(*mut SdlEventRaw, c_int) -> c_int>,
    swap_window_fn: unsafe extern "C" fn(*mut c_void),
    destroy_window_fn: unsafe extern "C" fn(*mut c_void),
    gl_delete_ctx_fn: unsafe extern "C" fn(*mut c_void),
    quit_fn: unsafe extern "C" fn(),
    enable_screensaver_fn: Option<unsafe extern "C" fn()>,
    disable_screensaver_fn: Option<unsafe extern "C" fn()>,
    gl_get_proc_address_fn: Option<unsafe extern "C" fn(*const c_char) -> *mut c_void>,
}

impl WebOsWindow {
    #[cfg(unix)]
    pub fn open(title: &str, width: i32, height: i32, fullscreen: bool) -> Result<Self, String> {
        unsafe {
            if fullscreen {
                for (k, v) in [
                    ("EGL_PLATFORM", "wayland"),
                    ("XDG_RUNTIME_DIR", "/tmp/xdg"),
                    ("XKB_CONFIG_ROOT", "/usr/share/X11/xkb"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                ] {
                    let ck = CString::new(k).map_err(|e| e.to_string())?;
                    let cv = CString::new(v).map_err(|e| e.to_string())?;
                    setenv(ck.as_ptr(), cv.as_ptr(), 0);
                }
            }
            let mut handle = std::ptr::null_mut();
            let mut loaded_path = "";
            for lib in sdl2_candidate_paths() {
                let c_lib = CString::new(lib).map_err(|e| e.to_string())?;
                handle = dlopen(c_lib.as_ptr(), 1);
                if !handle.is_null() {
                    loaded_path = lib;
                    break;
                }
            }
            if handle.is_null() {
                return Err("libSDL2-2.0.so.0 not found in any candidate path".into());
            }
            twitch_core::rtw_info!("webos", "Loaded SDL2 library: {loaded_path}");

            macro_rules! sym {
                ($name:expr, $ty:ty) => {{
                    let cs = CString::new($name).map_err(|e| e.to_string())?;
                    let p = dlsym(handle, cs.as_ptr());
                    if p.is_null() {
                        return Err(format!("Missing SDL2 symbol: {}", $name));
                    }
                    std::mem::transmute::<*mut c_void, $ty>(p)
                }};
            }
            macro_rules! opt_sym {
                ($name:expr, $ty:ty) => {{
                    let cs = CString::new($name).map_err(|e| e.to_string())?;
                    let p = dlsym(handle, cs.as_ptr());
                    if p.is_null() {
                        None
                    } else {
                        Some(std::mem::transmute::<*mut c_void, $ty>(p))
                    }
                }};
            }

            let sdl_init = sym!("SDL_Init", unsafe extern "C" fn(c_uint) -> c_int);
            let sdl_get_error = opt_sym!("SDL_GetError", unsafe extern "C" fn() -> *const c_char);
            let gl_set_attr = sym!(
                "SDL_GL_SetAttribute",
                unsafe extern "C" fn(c_int, c_int) -> c_int
            );
            let create_window = sym!(
                "SDL_CreateWindow",
                unsafe extern "C" fn(
                    *const c_char,
                    c_int,
                    c_int,
                    c_int,
                    c_int,
                    c_uint,
                ) -> *mut c_void
            );
            let gl_create_ctx = sym!(
                "SDL_GL_CreateContext",
                unsafe extern "C" fn(*mut c_void) -> *mut c_void
            );
            let gl_set_swap = opt_sym!(
                "SDL_GL_SetSwapInterval",
                unsafe extern "C" fn(c_int) -> c_int
            );
            let poll_event_fn = sym!(
                "SDL_PollEvent",
                unsafe extern "C" fn(*mut SdlEventRaw) -> c_int
            );
            let wait_event_timeout_fn = opt_sym!(
                "SDL_WaitEventTimeout",
                unsafe extern "C" fn(*mut SdlEventRaw, c_int) -> c_int
            );
            let swap_window_fn = sym!("SDL_GL_SwapWindow", unsafe extern "C" fn(*mut c_void));
            let destroy_window_fn = sym!("SDL_DestroyWindow", unsafe extern "C" fn(*mut c_void));
            let gl_delete_ctx_fn = sym!("SDL_GL_DeleteContext", unsafe extern "C" fn(*mut c_void));
            let quit_fn = sym!("SDL_Quit", unsafe extern "C" fn());
            let enable_screensaver_fn = opt_sym!("SDL_EnableScreenSaver", unsafe extern "C" fn());
            let disable_screensaver_fn = opt_sym!("SDL_DisableScreenSaver", unsafe extern "C" fn());
            let gl_get_proc_address_fn = opt_sym!(
                "SDL_GL_GetProcAddress",
                unsafe extern "C" fn(*const c_char) -> *mut c_void
            );
            let set_hint = sym!(
                "SDL_SetHint",
                unsafe extern "C" fn(*const c_char, *const c_char) -> c_int
            );

            let last_sdl_err = || -> String {
                if let Some(f) = sdl_get_error {
                    let p = f();
                    if !p.is_null() {
                        return CStr::from_ptr(p).to_string_lossy().into_owned();
                    }
                }
                "unknown".into()
            };

            for (k, v) in [
                ("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true"),
                ("SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT", "true"),
                ("SDL_WEBOS_ACCESS_POLICY_RIBBON", "false"),
            ] {
                let ck = CString::new(k).map_err(|e| e.to_string())?;
                let cv = CString::new(v).map_err(|e| e.to_string())?;
                set_hint(ck.as_ptr(), cv.as_ptr());
            }
            if sdl_init(0x20) != 0 {
                return Err(format!("SDL_Init(VIDEO) failed: {}", last_sdl_err()));
            }
            gl_set_attr(0, 8);
            gl_set_attr(1, 8);
            gl_set_attr(2, 8);
            gl_set_attr(3, 8);
            gl_set_attr(21, 4); // SDL_GL_CONTEXT_PROFILE_ES
            gl_set_attr(17, 2); // GLES major 2
            gl_set_attr(18, 0); // GLES minor 0

            let c_title = CString::new(title).map_err(|e| e.to_string())?;
            let flags = 0x02 | 0x04 | if fullscreen { 0x01 } else { 0 };
            let window = create_window(
                c_title.as_ptr(),
                0x1FFF_0000,
                0x1FFF_0000,
                width,
                height,
                flags,
            );
            if window.is_null() {
                let err = last_sdl_err();
                quit_fn();
                return Err(format!("SDL_CreateWindow failed: {err}"));
            }
            let gl_ctx = gl_create_ctx(window);
            if gl_ctx.is_null() {
                let err = last_sdl_err();
                destroy_window_fn(window);
                quit_fn();
                return Err(format!("SDL_GL_CreateContext failed: {err}"));
            }
            if let Some(set_swap) = gl_set_swap {
                let _ = set_swap(1);
            }
            twitch_core::rtw_info!(
                "webos",
                "SDL2 window & GLES2 context ready ({width}x{height}, fullscreen={fullscreen})"
            );
            Ok(Self {
                _lib: handle,
                window,
                gl_ctx,
                poll_event_fn,
                wait_event_timeout_fn,
                swap_window_fn,
                destroy_window_fn,
                gl_delete_ctx_fn,
                quit_fn,
                enable_screensaver_fn,
                disable_screensaver_fn,
                gl_get_proc_address_fn,
            })
        }
    }

    pub fn set_screensaver_enabled(&self, enabled: bool) {
        unsafe {
            if enabled {
                if let Some(f) = self.enable_screensaver_fn {
                    f();
                }
            } else if let Some(f) = self.disable_screensaver_fn {
                f();
            }
        }
    }

    fn decode_raw_event(ev: &SdlEventRaw) -> Option<PlatformEvent> {
        unsafe {
            match ev.event_type {
                0x100 => Some(PlatformEvent::Quit),
                0x103 => Some(PlatformEvent::Background),
                0x106 => Some(PlatformEvent::Foreground),
                0x200 => {
                    if ev.raw[12] == 14 {
                        Some(PlatformEvent::Quit)
                    } else {
                        None
                    }
                }
                0x300 => keymap::decode_sdl_keydown_event(&ev.raw, is_webos_runtime()),
                0x301 => keymap::decode_sdl_keydown(&ev.raw, is_webos_runtime())
                    .map(PlatformEvent::KeyUp),
                0x401 => {
                    let off = if is_webos_runtime() { 24 } else { 20 };
                    let x = i32::from_ne_bytes([
                        ev.raw[off],
                        ev.raw[off + 1],
                        ev.raw[off + 2],
                        ev.raw[off + 3],
                    ]);
                    let y = i32::from_ne_bytes([
                        ev.raw[off + 4],
                        ev.raw[off + 5],
                        ev.raw[off + 6],
                        ev.raw[off + 7],
                    ]);
                    Some(PlatformEvent::PointerClick { x, y })
                }
                0x403 => {
                    let off = if is_webos_runtime() { 24 } else { 20 };
                    let dy = i32::from_ne_bytes([
                        ev.raw[off],
                        ev.raw[off + 1],
                        ev.raw[off + 2],
                        ev.raw[off + 3],
                    ]);
                    if dy != 0 {
                        Some(PlatformEvent::Wheel { dy })
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
    }

    pub fn poll_event(&mut self) -> Option<PlatformEvent> {
        unsafe {
            let mut ev = SdlEventRaw { raw: [0u8; 64] };
            while (self.poll_event_fn)(&mut ev) != 0 {
                if let Some(pe) = Self::decode_raw_event(&ev) {
                    return Some(pe);
                }
            }
            None
        }
    }

    pub fn wait_event_timeout(&mut self, timeout_ms: i32) -> Option<PlatformEvent> {
        unsafe {
            if let Some(wait_fn) = self.wait_event_timeout_fn {
                let mut ev = SdlEventRaw { raw: [0u8; 64] };
                if wait_fn(&mut ev, timeout_ms) != 0 {
                    return Self::decode_raw_event(&ev).or_else(|| self.poll_event());
                }
                return None;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(timeout_ms.max(1) as u64));
        self.poll_event()
    }

    pub fn gl_get_proc_address_fn(
        &self,
    ) -> Option<unsafe extern "C" fn(*const c_char) -> *mut c_void> {
        self.gl_get_proc_address_fn
    }

    pub fn swap_buffers(&mut self) {
        unsafe {
            (self.swap_window_fn)(self.window);
        }
    }
}

impl Drop for WebOsWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.gl_ctx.is_null() {
                (self.gl_delete_ctx_fn)(self.gl_ctx);
            }
            if !self.window.is_null() {
                (self.destroy_window_fn)(self.window);
            }
            (self.quit_fn)();
        }
    }
}

/// Minimal dynamically loaded OpenGL ES 2.0 context for framebuffer clear and GPU diagnostics.
pub struct Gles2BasicContext {
    _lib: *mut c_void,
    gl_viewport: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    gl_clear_color: unsafe extern "C" fn(c_float, c_float, c_float, c_float),
    gl_clear: unsafe extern "C" fn(c_uint),
    pub vendor: String,
    pub renderer: String,
    pub version: String,
}

impl Gles2BasicContext {
    #[cfg(unix)]
    pub fn try_init() -> Result<Self, String> {
        unsafe {
            let mut handle = std::ptr::null_mut();
            for lib in ["libGLESv2.so.2", "libGLESv2.so"] {
                let c_lib = CString::new(lib).map_err(|e| e.to_string())?;
                handle = dlopen(c_lib.as_ptr(), 1);
                if !handle.is_null() {
                    break;
                }
            }
            if handle.is_null() {
                return Err("libGLESv2.so.2 not found".into());
            }
            macro_rules! gl_sym {
                ($name:expr, $ty:ty) => {{
                    let cs = CString::new($name).map_err(|e| e.to_string())?;
                    let p = dlsym(handle, cs.as_ptr());
                    if p.is_null() {
                        return Err(format!("Missing GLES2 symbol: {}", $name));
                    }
                    std::mem::transmute::<*mut c_void, $ty>(p)
                }};
            }

            let gl_viewport = gl_sym!(
                "glViewport",
                unsafe extern "C" fn(c_int, c_int, c_int, c_int)
            );
            let gl_clear_color = gl_sym!(
                "glClearColor",
                unsafe extern "C" fn(c_float, c_float, c_float, c_float)
            );
            let gl_clear = gl_sym!("glClear", unsafe extern "C" fn(c_uint));
            let gl_get_string =
                gl_sym!("glGetString", unsafe extern "C" fn(c_uint) -> *const c_char);

            let read_gl_str = |en: c_uint| -> String {
                let ptr = gl_get_string(en);
                if ptr.is_null() {
                    "unknown".into()
                } else {
                    CStr::from_ptr(ptr).to_string_lossy().into_owned()
                }
            };
            let vendor = read_gl_str(0x1F00);
            let renderer = read_gl_str(0x1F01);
            let version = read_gl_str(0x1F02);

            Ok(Self {
                _lib: handle,
                gl_viewport,
                gl_clear_color,
                gl_clear,
                vendor,
                renderer,
                version,
            })
        }
    }

    pub fn clear_frame(&self, width: i32, height: i32, r: f32, g: f32, b: f32, a: f32) {
        unsafe {
            (self.gl_viewport)(0, 0, width, height);
            (self.gl_clear_color)(r, g, b, a);
            (self.gl_clear)(0x0000_4000); // GL_COLOR_BUFFER_BIT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::keymap::*;
    use super::*;

    #[test]
    fn starfish_load_json_contains_app_id_and_bufferstream() {
        let s = build_starfish_load_json(1920, 1080, 48_000);
        assert!(s.contains("org.rusttwitch.app"));
        assert!(s.contains("BUFFERSTREAM"));
        assert!(s.contains("1920"));
    }

    #[test]
    fn system_sdl2_is_first_candidate() {
        assert_eq!(sdl2_candidate_paths()[0], "/usr/lib/libSDL2-2.0.so.0");
    }

    #[test]
    fn webos_remote_keys_and_exit_decode() {
        assert_eq!(map_sdl_keycode(WEBOS_KEY_BACK), Some(RemoteKey::Back));
        assert_eq!(map_sdl_scancode(WEBOS_SCANCODE_BACK), Some(RemoteKey::Back));
        assert_eq!(map_sdl_scancode(486), Some(RemoteKey::Red));

        let mut raw_webos = [0u8; 64];
        raw_webos[16] = 1;
        raw_webos[20..24].copy_from_slice(&82i32.to_ne_bytes());
        raw_webos[24..28].copy_from_slice(&0x4000_0052i32.to_ne_bytes());
        assert_eq!(decode_sdl_keydown(&raw_webos, true), Some(RemoteKey::Up));

        let mut ev_exit = [0u8; 64];
        ev_exit[16] = 1;
        ev_exit[24..28].copy_from_slice(&WEBOS_KEY_EXIT.to_ne_bytes());
        assert_eq!(
            decode_sdl_keydown_event(&ev_exit, true),
            Some(PlatformEvent::Quit)
        );
    }
}

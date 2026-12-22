//! Proven LG webOS 3.5 SDL2 (`WebOsWindow`) + GLES 2.0 (`Gles2Renderer`) platform layer.
//!
//! Anchored 1:1 on `Dizhuen/RustTube`:
//! - Dynamic `dlopen("libSDL2-2.0.so.0", 1)` and `dlopen("libGLESv2.so.2", 1)` (never bundled).
//! - Wayland EGL env vars + `SDL_WEBOS_ACCESS_POLICY_KEYS_BACK`/`EXIT` hints.
//! - webOS broken SDL2 ABI event struct offset detection (`raw[16]==1 && raw[18]==0 && raw[19]==0`).
//! - `WEBOS_KEY_EXIT (1001)` -> `Quit`, `WEBOS_KEY_BACK (461)` -> `Back`, `WEBOS_KEY_BLUE (406)` -> `Blue`.
//! - Single-upload double-buffered VBO (`glDrawArrays`), `glBlendFuncSeparate` for `alpha=0`
//!   punch-through, `highp` UVs in `alpha_prog` for crisp Cyrillic Roboto text on Mali-450.

pub mod starfish;

use std::ffi::{c_void, CString};
use std::os::raw::{c_char, c_int, c_uint};
use std::ptr;
use std::sync::atomic::{AtomicU8, Ordering};

use rusttwitch_core::cache::ByteBoundedLru;
use rusttwitch_core::error::{Error, Result};
use rusttwitch_core::jpeg::RgbaImage;
use rusttwitch_ui::font_atlas::{decode_atlas_alpha, find_glyph, ATLAS_H, ATLAS_W, BAKED_SIZE};
use rusttwitch_ui::icon_atlas::{decode_icon_atlas, icon_uv, ICON_ATLAS_H, ICON_ATLAS_W};
use rusttwitch_ui::{Color, DrawCmd, DrawList, RemoteKey, LOGICAL_H, LOGICAL_W};

const RTLD_LAZY: c_int = 1;

// LG webOS remote keycodes
const WEBOS_KEY_BACK: i32 = 461;
const WEBOS_KEY_RED: i32 = 403;
const WEBOS_KEY_GREEN: i32 = 404;
const WEBOS_KEY_YELLOW: i32 = 405;
const WEBOS_KEY_BLUE: i32 = 406;
const WEBOS_KEY_PLAY: i32 = 415;
const WEBOS_KEY_PAUSE: i32 = 19;
const WEBOS_KEY_INFO: i32 = 457;
const WEBOS_KEY_EXIT: i32 = 1001;

// Standard SDL2 keycodes
const SDLK_RETURN: i32 = 13;
const SDLK_ESCAPE: i32 = 27;
const SDLK_BACKSPACE: i32 = 8;
const SDLK_SPACE: i32 = 32;
const SDLK_B: i32 = 98;
const SDLK_C: i32 = 99;
const SDLK_I: i32 = 105;
const SDLK_Q: i32 = 113;
const SDLK_RIGHT: i32 = 0x4000_004F;
const SDLK_LEFT: i32 = 0x4000_0050;
const SDLK_DOWN: i32 = 0x4000_0051;
const SDLK_UP: i32 = 0x4000_0052;
const SDLK_KP_ENTER: i32 = 0x4000_0058;

const SDL_QUIT: u32 = 0x100;
const SDL_KEYDOWN: u32 = 0x300;
const SDL_MOUSEMOTION: u32 = 0x400;
const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
const SDL_MOUSEWHEEL: u32 = 0x403;

// Latched SDL_KeyboardEvent ABI: 0 = unknown, 1 = standard, 2 = webOS 3.5 shifted
static LATCHED_SDL_KEY_ABI: AtomicU8 = AtomicU8::new(0);

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn setenv(name: *const c_char, value: *const c_char, overwrite: c_int) -> c_int;
}

unsafe fn load_sym<T>(handle: *mut c_void, name: &str) -> Result<T> {
    let c = CString::new(name).map_err(|e| Error::Platform(e.to_string()))?;
    let p = dlsym(handle, c.as_ptr());
    if p.is_null() {
        return Err(Error::Platform(format!("missing symbol {name}")));
    }
    Ok(std::mem::transmute_copy(&p))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlatformEvent {
    Key { key: RemoteKey, repeat: bool },
    PointerMove { x: f32, y: f32 },
    PointerClick { x: f32, y: f32 },
    Wheel { dx: i32, dy: i32 },
    Quit,
}

type SdlSetHintFn = unsafe extern "C" fn(*const c_char, *const c_char) -> c_int;
type SdlInitFn = unsafe extern "C" fn(u32) -> c_int;
type SdlQuitFn = unsafe extern "C" fn();
type SdlGlSetAttrFn = unsafe extern "C" fn(c_int, c_int) -> c_int;
type SdlCreateWinFn =
    unsafe extern "C" fn(*const c_char, c_int, c_int, c_int, c_int, u32) -> *mut c_void;
type SdlDestroyWinFn = unsafe extern "C" fn(*mut c_void);
type SdlGlCreateCtxFn = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type SdlGlDeleteCtxFn = unsafe extern "C" fn(*mut c_void);
type SdlGlSetSwapFn = unsafe extern "C" fn(c_int) -> c_int;
type SdlGlSwapFn = unsafe extern "C" fn(*mut c_void);
type SdlPollEventFn = unsafe extern "C" fn(*mut u8) -> c_int;
type SdlWaitEventTimeoutFn = unsafe extern "C" fn(*mut u8, c_int) -> c_int;

pub struct WebOsWindow {
    win: *mut c_void,
    gl_ctx: *mut c_void,
    pub width: u32,
    pub height: u32,
    destroy_win: SdlDestroyWinFn,
    delete_ctx: SdlGlDeleteCtxFn,
    quit: SdlQuitFn,
    swap: SdlGlSwapFn,
    poll_ev: SdlPollEventFn,
    wait_ev: SdlWaitEventTimeoutFn,
    last_ptr_x: f32,
    last_ptr_y: f32,
}

impl WebOsWindow {
    pub fn open(title: &str, width: u32, height: u32, fullscreen: bool) -> Result<Self> {
        if fullscreen {
            set_env_default("EGL_PLATFORM", "wayland");
            set_env_default("XDG_RUNTIME_DIR", "/tmp/xdg");
            set_env_default("XKB_CONFIG_ROOT", "/usr/share/X11/xkb");
            set_env_default("WAYLAND_DISPLAY", "wayland-0");
        }

        let mut handle = ptr::null_mut();
        for name in &["libSDL2-2.0.so.0", "libSDL2.so"] {
            if let Ok(c) = CString::new(*name) {
                let h = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
                if !h.is_null() {
                    handle = h;
                    break;
                }
            }
        }
        if handle.is_null() {
            return Err(Error::Platform("failed to dlopen libSDL2-2.0.so.0".into()));
        }

        unsafe {
            let set_hint: Option<SdlSetHintFn> = load_sym(handle, "SDL_SetHint").ok();
            let init: SdlInitFn = load_sym(handle, "SDL_Init")?;
            let quit: SdlQuitFn = load_sym(handle, "SDL_Quit")?;
            let gl_set_attr: SdlGlSetAttrFn = load_sym(handle, "SDL_GL_SetAttribute")?;
            let create_win: SdlCreateWinFn = load_sym(handle, "SDL_CreateWindow")?;
            let destroy_win: SdlDestroyWinFn = load_sym(handle, "SDL_DestroyWindow")?;
            let create_ctx: SdlGlCreateCtxFn = load_sym(handle, "SDL_GL_CreateContext")?;
            let delete_ctx: SdlGlDeleteCtxFn = load_sym(handle, "SDL_GL_DeleteContext")?;
            let set_swap: Option<SdlGlSetSwapFn> = load_sym(handle, "SDL_GL_SetSwapInterval").ok();
            let swap: SdlGlSwapFn = load_sym(handle, "SDL_GL_SwapWindow")?;
            let poll_ev: SdlPollEventFn = load_sym(handle, "SDL_PollEvent")?;
            let wait_ev: SdlWaitEventTimeoutFn = load_sym(handle, "SDL_WaitEventTimeout")?;

            if let Some(sh) = set_hint {
                for (k, v) in [
                    ("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true"),
                    ("SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT", "true"),
                ] {
                    if let (Ok(kc), Ok(vc)) = (CString::new(k), CString::new(v)) {
                        let _ = sh(kc.as_ptr(), vc.as_ptr());
                    }
                }
            }

            if init(0x20) != 0 {
                return Err(Error::Platform("SDL_Init(SDL_INIT_VIDEO) failed".into()));
            }

            // RGBA8888 + OpenGL ES 2.0 (exact RustTube attrs)
            let _ = gl_set_attr(0, 8); // RED_SIZE
            let _ = gl_set_attr(1, 8); // GREEN_SIZE
            let _ = gl_set_attr(2, 8); // BLUE_SIZE
            let _ = gl_set_attr(3, 8); // ALPHA_SIZE
            let _ = gl_set_attr(21, 4); // CONTEXT_PROFILE_ES
            let _ = gl_set_attr(17, 2); // CONTEXT_MAJOR_VERSION
            let _ = gl_set_attr(18, 0); // CONTEXT_MINOR_VERSION

            let title_c = CString::new(title).unwrap_or_else(|_| CString::new("RustTwitch").unwrap());
            let flags = 0x02u32 | 0x04u32 | if fullscreen { 0x01u32 } else { 0 };
            let win = create_win(
                title_c.as_ptr(),
                0x1FFF_0000,
                0x1FFF_0000,
                width as c_int,
                height as c_int,
                flags,
            );
            if win.is_null() {
                quit();
                return Err(Error::Platform("SDL_CreateWindow failed".into()));
            }

            let gl_ctx = create_ctx(win);
            if gl_ctx.is_null() {
                destroy_win(win);
                quit();
                return Err(Error::Platform("SDL_GL_CreateContext failed".into()));
            }

            if let Some(ss) = set_swap {
                let _ = ss(1);
            }

            Ok(Self {
                win,
                gl_ctx,
                width,
                height,
                destroy_win,
                delete_ctx,
                quit,
                swap,
                poll_ev,
                wait_ev,
                last_ptr_x: -100.0,
                last_ptr_y: -100.0,
            })
        }
    }

    pub fn swap_buffers(&self) {
        unsafe {
            (self.swap)(self.win);
        }
    }

    pub fn poll_events(&mut self, wait_ms: i32, out: &mut Vec<PlatformEvent>) {
        out.clear();
        let mut raw = [0u8; 64];
        let mut latest_motion: Option<(f32, f32)> = None;
        let first = unsafe {
            if wait_ms > 0 {
                (self.wait_ev)(raw.as_mut_ptr(), wait_ms)
            } else {
                (self.poll_ev)(raw.as_mut_ptr())
            }
        };
        if first != 0 {
            self.decode_event(&raw, out, &mut latest_motion);
            while unsafe { (self.poll_ev)(raw.as_mut_ptr()) } != 0 {
                self.decode_event(&raw, out, &mut latest_motion);
            }
        }
        // Coalesce Magic Remote motion to latest point per frame with 3px gyro deadzone.
        if let Some((lx, ly)) = latest_motion {
            let dx = lx - self.last_ptr_x;
            let dy = ly - self.last_ptr_y;
            if dx * dx + dy * dy >= 9.0 {
                self.last_ptr_x = lx;
                self.last_ptr_y = ly;
                out.push(PlatformEvent::PointerMove { x: lx, y: ly });
            }
        }
    }

    fn decode_event(
        &self,
        raw: &[u8; 64],
        out: &mut Vec<PlatformEvent>,
        latest_motion: &mut Option<(f32, f32)>,
    ) {
        let ev_type = u32::from_ne_bytes([raw[0], raw[1], raw[2], raw[3]]);
        match ev_type {
            SDL_QUIT => out.push(PlatformEvent::Quit),
            SDL_KEYDOWN => {
                // Spotifast-verified LG webOS 3.5 latched SDL_KeyboardEvent ABI detector:
                // On webOS 3.5 libSDL2, bytes 16..20 hold state/repeat/uninitialized padding,
                // keysym.scancode is at 20..24, and keysym.sym is at 24..28.
                let std_sc = i32::from_ne_bytes([raw[16], raw[17], raw[18], raw[19]]);
                let wos_sc = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
                let mut abi = LATCHED_SDL_KEY_ABI.load(Ordering::Relaxed);
                if abi == 0 {
                    let looks_webos = (!(4..=512).contains(&std_sc)
                        || matches!(std_sc, 0x0100 | 0x0101 | 0x0200))
                        && (4..=1024).contains(&wos_sc);
                    abi = if looks_webos { 2 } else { 1 };
                    LATCHED_SDL_KEY_ABI.store(abi, Ordering::Relaxed);
                }
                let (scancode, sym, repeat) = if abi == 2 {
                    let rep = raw[17] != 0;
                    let sc = wos_sc;
                    let sy = i32::from_ne_bytes([raw[24], raw[25], raw[26], raw[27]]);
                    (sc, sy, rep)
                } else {
                    let rep = raw[13] != 0;
                    let sc = std_sc;
                    let sy = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
                    (sc, sy, rep)
                };
                if let Some(ev) = map_keycode(scancode, sym, repeat) {
                    out.push(ev);
                }
            }
            SDL_MOUSEMOTION => {
                let px = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]) as f32;
                let py = i32::from_ne_bytes([raw[24], raw[25], raw[26], raw[27]]) as f32;
                let lx = (px * LOGICAL_W / (self.width.max(1) as f32)).clamp(0.0, LOGICAL_W);
                let ly = (py * LOGICAL_H / (self.height.max(1) as f32)).clamp(0.0, LOGICAL_H);
                *latest_motion = Some((lx, ly));
            }
            SDL_MOUSEBUTTONDOWN => {
                // Filter strictly for primary button (Magic Remote OK / Left click == 1)
                let button = raw[16];
                if button == 1 {
                    let px = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]) as f32;
                    let py = i32::from_ne_bytes([raw[24], raw[25], raw[26], raw[27]]) as f32;
                    let lx = (px * LOGICAL_W / (self.width.max(1) as f32)).clamp(0.0, LOGICAL_W);
                    let ly = (py * LOGICAL_H / (self.height.max(1) as f32)).clamp(0.0, LOGICAL_H);
                    out.push(PlatformEvent::PointerClick { x: lx, y: ly });
                }
            }
            SDL_MOUSEWHEEL => {
                let dx = i32::from_ne_bytes([raw[16], raw[17], raw[18], raw[19]]);
                let dy = i32::from_ne_bytes([raw[20], raw[21], raw[22], raw[23]]);
                if dx != 0 || dy != 0 {
                    out.push(PlatformEvent::Wheel { dx, dy });
                }
            }
            _ => {}
        }
    }
}

impl Drop for WebOsWindow {
    fn drop(&mut self) {
        unsafe {
            (self.delete_ctx)(self.gl_ctx);
            (self.destroy_win)(self.win);
            (self.quit)();
        }
    }
}

fn set_env_default(k: &str, v: &str) {
    if let (Ok(kc), Ok(vc)) = (CString::new(k), CString::new(v)) {
        unsafe {
            let _ = setenv(kc.as_ptr(), vc.as_ptr(), 0);
        }
    }
}

/// Hardware-verified LG webOS 3.5 scancode + SDL keycode mapper (matching `spotifast`).
pub fn map_keycode(scancode: i32, sym: i32, repeat: bool) -> Option<PlatformEvent> {
    let from_sc = match scancode {
        82 => Some(RemoteKey::Up),
        81 => Some(RemoteKey::Down),
        80 => Some(RemoteKey::Left),
        79 => Some(RemoteKey::Right),
        40 | 88 => Some(RemoteKey::Ok),
        482 | 41 | 42 => Some(RemoteKey::Back),
        486 | 403 => Some(RemoteKey::Red),
        487 | 404 => Some(RemoteKey::Green),
        488 | 405 => Some(RemoteKey::Yellow),
        489 | 406 => Some(RemoteKey::Blue),
        450 | 452 | 454 | 455 | 415 | 261 | 72 => Some(RemoteKey::PlayPause),
        _ => None,
    };
    if let Some(key) = from_sc {
        return Some(PlatformEvent::Key { key, repeat });
    }

    match sym {
        WEBOS_KEY_EXIT | SDLK_Q => Some(PlatformEvent::Quit),
        WEBOS_KEY_BACK | SDLK_ESCAPE | SDLK_BACKSPACE => {
            Some(PlatformEvent::Key { key: RemoteKey::Back, repeat })
        }
        SDLK_UP => Some(PlatformEvent::Key { key: RemoteKey::Up, repeat }),
        SDLK_DOWN => Some(PlatformEvent::Key { key: RemoteKey::Down, repeat }),
        SDLK_LEFT => Some(PlatformEvent::Key { key: RemoteKey::Left, repeat }),
        SDLK_RIGHT => Some(PlatformEvent::Key { key: RemoteKey::Right, repeat }),
        SDLK_RETURN | SDLK_KP_ENTER => {
            Some(PlatformEvent::Key { key: RemoteKey::Ok, repeat })
        }
        WEBOS_KEY_PLAY | WEBOS_KEY_PAUSE | SDLK_SPACE => {
            Some(PlatformEvent::Key { key: RemoteKey::PlayPause, repeat })
        }
        WEBOS_KEY_BLUE | SDLK_C | SDLK_B => {
            Some(PlatformEvent::Key { key: RemoteKey::Blue, repeat })
        }
        WEBOS_KEY_RED => Some(PlatformEvent::Key { key: RemoteKey::Red, repeat }),
        WEBOS_KEY_GREEN => Some(PlatformEvent::Key { key: RemoteKey::Green, repeat }),
        WEBOS_KEY_YELLOW => Some(PlatformEvent::Key { key: RemoteKey::Yellow, repeat }),
        WEBOS_KEY_INFO | SDLK_I => Some(PlatformEvent::Key { key: RemoteKey::Info, repeat }),
        _ => None,
    }
}

// ============================================================================
// GLES 2.0 Single-Upload Double-Buffered Batch Renderer (Mali-400/450 60 FPS)
// ============================================================================

const GL_COLOR_BUFFER_BIT: c_uint = 0x4000;
const GL_TRIANGLES: c_uint = 0x0004;
const GL_BLEND: c_uint = 0x0BE2;
const GL_SRC_ALPHA: c_uint = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: c_uint = 0x0303;
const GL_ONE: c_uint = 0x0001;
const GL_ARRAY_BUFFER: c_uint = 0x8892;
const GL_STREAM_DRAW: c_uint = 0x88E0;
const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_TEXTURE0: c_uint = 0x84C0;
const GL_ALPHA: c_uint = 0x1906;
const GL_RGBA: c_uint = 0x1908;
const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_FLOAT: c_uint = 0x1406;
const GL_LINEAR: c_int = 0x2601;
const GL_CLAMP_TO_EDGE: c_int = 0x812F;
const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
const GL_TEXTURE_MAG_FILTER: c_uint = 0x2800;
const GL_TEXTURE_WRAP_S: c_uint = 0x2802;
const GL_TEXTURE_WRAP_T: c_uint = 0x2803;
const GL_VERTEX_SHADER: c_uint = 0x8B31;
const GL_FRAGMENT_SHADER: c_uint = 0x8B30;
const GL_UNPACK_ALIGNMENT: c_uint = 0x0CF5;

#[repr(C)]
#[derive(Clone, Copy)]
struct BatchVert {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    col: [u8; 4],
    stroke: [u8; 4],
    params: [f32; 4],
    lx: f32,
    ly: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProgKind {
    Solid,
    Alpha,
    Rgba,
    Sdf,
    RoundedTex,
}

struct DrawRun {
    prog: ProgKind,
    tex: c_uint,
    first: c_int,
    count: c_int,
}

struct GlFfi {
    viewport: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    clear_color: unsafe extern "C" fn(f32, f32, f32, f32),
    clear: unsafe extern "C" fn(c_uint),
    enable: unsafe extern "C" fn(c_uint),
    blend_func_sep: unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint),
    gen_buffers: unsafe extern "C" fn(c_int, *mut c_uint),
    bind_buffer: unsafe extern "C" fn(c_uint, c_uint),
    buffer_data: unsafe extern "C" fn(c_uint, isize, *const c_void, c_uint),
    gen_textures: unsafe extern "C" fn(c_int, *mut c_uint),
    delete_textures: unsafe extern "C" fn(c_int, *const c_uint),
    active_texture: unsafe extern "C" fn(c_uint),
    bind_texture: unsafe extern "C" fn(c_uint, c_uint),
    tex_param_i: unsafe extern "C" fn(c_uint, c_uint, c_int),
    pixel_store_i: unsafe extern "C" fn(c_uint, c_int),
    tex_image_2d: unsafe extern "C" fn(
        c_uint,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_uint,
        c_uint,
        *const c_void,
    ),
    tex_sub_image_2d: unsafe extern "C" fn(
        c_uint,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_uint,
        c_uint,
        *const c_void,
    ),
    create_shader: unsafe extern "C" fn(c_uint) -> c_uint,
    shader_source: unsafe extern "C" fn(c_uint, c_int, *const *const c_char, *const c_int),
    compile_shader: unsafe extern "C" fn(c_uint),
    create_program: unsafe extern "C" fn() -> c_uint,
    attach_shader: unsafe extern "C" fn(c_uint, c_uint),
    bind_attrib_loc: unsafe extern "C" fn(c_uint, c_uint, *const c_char),
    link_program: unsafe extern "C" fn(c_uint),
    use_program: unsafe extern "C" fn(c_uint),
    get_uniform_loc: unsafe extern "C" fn(c_uint, *const c_char) -> c_int,
    uniform_1i: unsafe extern "C" fn(c_int, c_int),
    enable_vertex_attrib: unsafe extern "C" fn(c_uint),
    vertex_attrib_ptr: unsafe extern "C" fn(c_uint, c_int, c_uint, u8, c_int, *const c_void),
    draw_arrays: unsafe extern "C" fn(c_uint, c_int, c_int),
    read_pixels: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void),
}

pub struct Gles2Renderer {
    gl: GlFfi,
    solid_prog: c_uint,
    alpha_prog: c_uint,
    rgba_prog: c_uint,
    sdf_prog: c_uint,
    rounded_tex_prog: c_uint,
    u_color_locs: [c_int; 5],
    color_mode: i32,
    vbos: [c_uint; 2],
    vbo_idx: usize,
    font_tex: c_uint,
    icon_tex: c_uint,
    video_tex: c_uint,
    video_tex_size: (u32, u32),
    thumbs: ByteBoundedLru<String, c_uint>,
    verts: Vec<BatchVert>,
    runs: Vec<DrawRun>,
}

const VS_SRC: &str = "\
attribute vec2 a_pos;
attribute vec2 a_uv;
attribute vec4 a_col;
attribute vec4 a_stroke;
attribute vec4 a_params;
attribute vec2 a_local;
varying vec2 v_uv;
varying vec4 v_col;
varying vec4 v_stroke;
varying vec4 v_params;
varying vec2 v_local;
void main() {
    gl_Position = vec4(a_pos, 0.0, 1.0);
    v_uv = a_uv;
    v_col = a_col;
    v_stroke = a_stroke;
    v_params = a_params;
    v_local = a_local;
}
";

const FS_SOLID: &str = "\
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform int u_color_mode;
vec3 sleep_fx(vec3 c) {
    if (u_color_mode == 1) return vec3(min(1.0, c.r * 1.06), c.g * 0.78, c.b * 0.42);
    if (u_color_mode == 2) { float y = dot(c, vec3(0.55, 0.35, 0.10)); return vec3(min(1.0, max(c.r, y) * 1.05), c.g * 0.28, c.b * 0.08); }
    if (u_color_mode == 3) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y); }
    if (u_color_mode == 4) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y * 1.04, y * 0.84, y * 0.56); }
    return c;
}
varying vec4 v_col;
float ign(vec2 n) {
    return fract(52.9829189 * fract(0.06711056 * n.x + 0.00583715 * n.y));
}
void main() {
    float n = (ign(gl_FragCoord.xy) - 0.5) * 0.95 / 255.0;
    gl_FragColor = vec4(sleep_fx(v_col.rgb + vec3(n)), v_col.a);
}
";

const FS_SDF: &str = "\
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform int u_color_mode;
vec3 sleep_fx(vec3 c) {
    if (u_color_mode == 1) return vec3(min(1.0, c.r * 1.06), c.g * 0.78, c.b * 0.42);
    if (u_color_mode == 2) { float y = dot(c, vec3(0.55, 0.35, 0.10)); return vec3(min(1.0, max(c.r, y) * 1.05), c.g * 0.28, c.b * 0.08); }
    if (u_color_mode == 3) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y); }
    if (u_color_mode == 4) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y * 1.04, y * 0.84, y * 0.56); }
    return c;
}
varying vec4 v_col;
varying vec4 v_stroke;
varying vec4 v_params;
varying vec2 v_local;
float sd_rbox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}
float ign(vec2 n) {
    return fract(52.9829189 * fract(0.06711056 * n.x + 0.00583715 * n.y));
}
void main() {
    vec2 b = v_params.xy;
    float r = min(v_params.z, min(b.x, b.y));
    float sw = v_params.w;
    float d = sd_rbox(v_local, b, r);
    if (sw < 0.0) {
        float blur = -sw;
        float a = 1.0 - smoothstep(-1.0, blur, d);
        gl_FragColor = vec4(sleep_fx(v_col.rgb), v_col.a * a * a);
    } else {
        float fill_a = 1.0 - smoothstep(-0.75, 0.75, d);
        vec4 col = vec4(v_col.rgb, v_col.a * fill_a);
        if (sw > 0.0) {
            float ring = smoothstep(-sw - 0.75, -sw + 0.75, d) * fill_a;
            col = mix(col, vec4(v_stroke.rgb, v_stroke.a * fill_a), ring * v_stroke.a);
        }
        float n = (ign(gl_FragCoord.xy) - 0.5) * 0.95 / 255.0;
        col.rgb = sleep_fx(col.rgb + vec3(n));
        gl_FragColor = col;
    }
}
";

const FS_ROUNDED_TEX: &str = "\
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform sampler2D u_tex;
uniform int u_color_mode;
vec3 sleep_fx(vec3 c) {
    if (u_color_mode == 1) return vec3(min(1.0, c.r * 1.06), c.g * 0.78, c.b * 0.42);
    if (u_color_mode == 2) { float y = dot(c, vec3(0.55, 0.35, 0.10)); return vec3(min(1.0, max(c.r, y) * 1.05), c.g * 0.28, c.b * 0.08); }
    if (u_color_mode == 3) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y); }
    if (u_color_mode == 4) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y * 1.04, y * 0.84, y * 0.56); }
    return c;
}
varying vec2 v_uv;
varying vec4 v_col;
varying vec4 v_params;
varying vec2 v_local;
float sd_rbox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}
void main() {
    vec2 b = v_params.xy;
    float r = min(v_params.z, min(b.x, b.y));
    float d = sd_rbox(v_local, b, r);
    float mask = 1.0 - smoothstep(-0.75, 0.75, d);
    vec4 tex = texture2D(u_tex, v_uv) * v_col;
    gl_FragColor = vec4(sleep_fx(tex.rgb), tex.a * mask);
}
";

const FS_ALPHA: &str = "\
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform sampler2D u_tex;
uniform int u_color_mode;
vec3 sleep_fx(vec3 c) {
    if (u_color_mode == 1) return vec3(min(1.0, c.r * 1.06), c.g * 0.78, c.b * 0.42);
    if (u_color_mode == 2) { float y = dot(c, vec3(0.55, 0.35, 0.10)); return vec3(min(1.0, max(c.r, y) * 1.05), c.g * 0.28, c.b * 0.08); }
    if (u_color_mode == 3) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y); }
    if (u_color_mode == 4) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y * 1.04, y * 0.84, y * 0.56); }
    return c;
}
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    float a = texture2D(u_tex, v_uv).a;
    gl_FragColor = vec4(sleep_fx(v_col.rgb), v_col.a * a);
}
";

const FS_RGBA: &str = "\
precision mediump float;
uniform sampler2D u_tex;
uniform int u_color_mode;
vec3 sleep_fx(vec3 c) {
    if (u_color_mode == 1) return vec3(min(1.0, c.r * 1.06), c.g * 0.78, c.b * 0.42);
    if (u_color_mode == 2) { float y = dot(c, vec3(0.55, 0.35, 0.10)); return vec3(min(1.0, max(c.r, y) * 1.05), c.g * 0.28, c.b * 0.08); }
    if (u_color_mode == 3) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y); }
    if (u_color_mode == 4) { float y = dot(c, vec3(0.299, 0.587, 0.114)); return vec3(y * 1.04, y * 0.84, y * 0.56); }
    return c;
}
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    vec4 tex = texture2D(u_tex, v_uv) * v_col;
    gl_FragColor = vec4(sleep_fx(tex.rgb), tex.a);
}
";

impl Gles2Renderer {
    pub fn try_init(texture_cache_mb: usize) -> Result<Self> {
        let mut h = ptr::null_mut();
        for name in &["libGLESv2.so.2", "libGLESv2.so"] {
            if let Ok(c) = CString::new(*name) {
                let ptr = unsafe { dlopen(c.as_ptr(), RTLD_LAZY) };
                if !ptr.is_null() {
                    h = ptr;
                    break;
                }
            }
        }
        if h.is_null() {
            return Err(Error::Platform("failed to dlopen libGLESv2.so.2".into()));
        }

        let gl = unsafe {
            GlFfi {
                viewport: load_sym(h, "glViewport")?,
                clear_color: load_sym(h, "glClearColor")?,
                clear: load_sym(h, "glClear")?,
                enable: load_sym(h, "glEnable")?,
                blend_func_sep: load_sym(h, "glBlendFuncSeparate")?,
                gen_buffers: load_sym(h, "glGenBuffers")?,
                bind_buffer: load_sym(h, "glBindBuffer")?,
                buffer_data: load_sym(h, "glBufferData")?,
                gen_textures: load_sym(h, "glGenTextures")?,
                delete_textures: load_sym(h, "glDeleteTextures")?,
                active_texture: load_sym(h, "glActiveTexture")?,
                bind_texture: load_sym(h, "glBindTexture")?,
                tex_param_i: load_sym(h, "glTexParameteri")?,
                pixel_store_i: load_sym(h, "glPixelStorei")?,
                tex_image_2d: load_sym(h, "glTexImage2D")?,
                tex_sub_image_2d: load_sym(h, "glTexSubImage2D")?,
                create_shader: load_sym(h, "glCreateShader")?,
                shader_source: load_sym(h, "glShaderSource")?,
                compile_shader: load_sym(h, "glCompileShader")?,
                create_program: load_sym(h, "glCreateProgram")?,
                attach_shader: load_sym(h, "glAttachShader")?,
                bind_attrib_loc: load_sym(h, "glBindAttribLocation")?,
                link_program: load_sym(h, "glLinkProgram")?,
                use_program: load_sym(h, "glUseProgram")?,
                get_uniform_loc: load_sym(h, "glGetUniformLocation")?,
                uniform_1i: load_sym(h, "glUniform1i")?,
                enable_vertex_attrib: load_sym(h, "glEnableVertexAttribArray")?,
                vertex_attrib_ptr: load_sym(h, "glVertexAttribPointer")?,
                draw_arrays: load_sym(h, "glDrawArrays")?,
                read_pixels: load_sym(h, "glReadPixels")?,
            }
        };

        let solid_prog = compile_program(&gl, VS_SRC, FS_SOLID);
        let alpha_prog = compile_program(&gl, VS_SRC, FS_ALPHA);
        let rgba_prog = compile_program(&gl, VS_SRC, FS_RGBA);
        let sdf_prog = compile_program(&gl, VS_SRC, FS_SDF);
        let rounded_tex_prog = compile_program(&gl, VS_SRC, FS_ROUNDED_TEX);
        let u_cm_name = CString::new("u_color_mode").unwrap();
        let progs = [solid_prog, alpha_prog, rgba_prog, sdf_prog, rounded_tex_prog];
        let mut u_color_locs = [-1i32; 5];
        unsafe {
            for (i, &p) in progs.iter().enumerate() {
                let loc = (gl.get_uniform_loc)(p, u_cm_name.as_ptr());
                u_color_locs[i] = loc;
                if loc >= 0 {
                    (gl.use_program)(p);
                    (gl.uniform_1i)(loc, 0);
                }
            }
        }

        let mut vbos = [0u32; 2];
        unsafe {
            (gl.gen_buffers)(2, vbos.as_mut_ptr());
        }

        // Upload Roboto Cyrillic font atlas (GL_ALPHA)
        let font_data = decode_atlas_alpha();
        let font_tex = upload_texture(&gl, ATLAS_W, ATLAS_H, GL_ALPHA, &font_data);

        // Upload Twitch TV SVG icon atlas (GL_RGBA)
        let icon_data = decode_icon_atlas();
        let icon_tex = upload_texture(&gl, ICON_ATLAS_W, ICON_ATLAS_H, GL_RGBA, &icon_data);

        let budget_bytes = texture_cache_mb.clamp(8, 64) * 1024 * 1024;

        Ok(Self {
            gl,
            solid_prog,
            alpha_prog,
            rgba_prog,
            sdf_prog,
            rounded_tex_prog,
            u_color_locs,
            color_mode: 0,
            vbos,
            vbo_idx: 0,
            font_tex,
            icon_tex,
            video_tex: 0,
            video_tex_size: (0, 0),
            thumbs: ByteBoundedLru::new(budget_bytes),
            verts: Vec::with_capacity(8192),
            runs: Vec::with_capacity(256),
        })
    }

    pub fn has_texture(&self, key: &str) -> bool {
        self.thumbs.contains_key(key)
    }

    pub fn set_color_mode(&mut self, mode: i32) {
        if self.color_mode == mode {
            return;
        }
        self.color_mode = mode;
        let progs = [
            self.solid_prog,
            self.alpha_prog,
            self.rgba_prog,
            self.sdf_prog,
            self.rounded_tex_prog,
        ];
        unsafe {
            for (i, &p) in progs.iter().enumerate() {
                let loc = self.u_color_locs[i];
                if loc >= 0 {
                    (self.gl.use_program)(p);
                    (self.gl.uniform_1i)(loc, mode);
                }
            }
        }
    }

    pub fn upload_thumbnail(&mut self, key: String, img: &RgbaImage) {
        let tex = upload_texture(&self.gl, img.width, img.height, GL_RGBA, &img.data);
        let bytes = (img.width as usize) * (img.height as usize) * 4;
        let evicted = self.thumbs.insert(key, tex, bytes);
        for old_tex in evicted {
            unsafe {
                (self.gl.delete_textures)(1, &old_tex);
            }
        }
    }

    pub fn upload_video_frame(&mut self, w: u32, h: u32, rgba: &[u8]) {
        if self.video_tex == 0 || self.video_tex_size != (w, h) {
            if self.video_tex != 0 {
                unsafe {
                    (self.gl.delete_textures)(1, &self.video_tex);
                }
            }
            self.video_tex = upload_texture(&self.gl, w, h, GL_RGBA, rgba);
            self.video_tex_size = (w, h);
        } else {
            unsafe {
                (self.gl.bind_texture)(GL_TEXTURE_2D, self.video_tex);
                (self.gl.pixel_store_i)(GL_UNPACK_ALIGNMENT, 1);
                (self.gl.tex_sub_image_2d)(
                    GL_TEXTURE_2D,
                    0,
                    0,
                    0,
                    w as c_int,
                    h as c_int,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    rgba.as_ptr() as *const c_void,
                );
            }
        }
    }

    pub fn clear_video_frame(&mut self) {
        if self.video_tex != 0 {
            unsafe {
                (self.gl.delete_textures)(1, &self.video_tex);
            }
            self.video_tex = 0;
            self.video_tex_size = (0, 0);
        }
    }

    pub fn render(&mut self, dl: &DrawList, win_w: u32, win_h: u32) {
        self.verts.clear();
        self.runs.clear();

        for cmd in &dl.cmds {
            match cmd {
                DrawCmd::RoundedRect {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    fill,
                    stroke,
                    stroke_w,
                } => {
                    if *radius <= 0.5 && *stroke_w <= 0.0 {
                        if fill[3] > 0 {
                            self.push_quad(ProgKind::Solid, 0, *x, *y, *w, *h, 0.0, 0.0, 1.0, 1.0, *fill, *fill);
                        }
                    } else {
                        self.push_sdf_quad(*x, *y, *w, *h, *radius, *fill, *stroke, *stroke_w, 0.0);
                    }
                }
                DrawCmd::ShadowRect {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    blur,
                    color,
                } => {
                    if color[3] > 0 && *blur > 0.5 {
                        self.push_sdf_quad(*x, *y, *w, *h, *radius, *color, [0, 0, 0, 0], -(*blur), *blur);
                    }
                }
                DrawCmd::GradientRect {
                    x,
                    y,
                    w,
                    h,
                    top,
                    bot,
                    ..
                } => {
                    self.push_quad(ProgKind::Solid, 0, *x, *y, *w, *h, 0.0, 0.0, 1.0, 1.0, *top, *bot);
                }
                DrawCmd::HorizGradientRect {
                    x,
                    y,
                    w,
                    h,
                    left,
                    right,
                    ..
                } => {
                    self.push_horiz_quad(*x, *y, *w, *h, *left, *right);
                }
                DrawCmd::Circle { cx, cy, r, color } => {
                    self.push_sdf_quad(*cx - *r, *cy - *r, *r * 2.0, *r * 2.0, *r, *color, [0, 0, 0, 0], 0.0, 0.0);
                }
                DrawCmd::Icon {
                    kind,
                    x,
                    y,
                    size,
                    tint,
                } => {
                    let (u0, v0, u1, v1) = icon_uv(*kind);
                    self.push_quad(
                        ProgKind::Rgba,
                        self.icon_tex,
                        *x,
                        *y,
                        *size,
                        *size,
                        u0,
                        v0,
                        u1,
                        v1,
                        *tint,
                        *tint,
                    );
                }
                DrawCmd::Image {
                    key,
                    x,
                    y,
                    w,
                    h,
                    radius,
                    tint,
                } => {
                    let tex = if key == "__video_frame__" {
                        self.video_tex
                    } else {
                        self.thumbs.get(key.as_str()).copied().unwrap_or(0)
                    };
                    if tex != 0 {
                        if *radius > 0.5 {
                            self.push_rounded_tex_quad(tex, *x, *y, *w, *h, *radius, *tint);
                        } else {
                            self.push_quad(ProgKind::Rgba, tex, *x, *y, *w, *h, 0.0, 0.0, 1.0, 1.0, *tint, *tint);
                        }
                    }
                }
                DrawCmd::Text {
                    text,
                    x,
                    y,
                    size,
                    color,
                    bold,
                    max_w,
                } => {
                    let scale = *size / BAKED_SIZE;
                    let mut pen_x = *x;
                    let limit = max_w.map(|mw| *x + mw).unwrap_or(LOGICAL_W);
                    for ch in text.chars() {
                        if let Some(g) = find_glyph(ch, *bold) {
                            let adv = (g.adv_16 as f32 / 16.0) * scale;
                            if pen_x + adv > limit {
                                break;
                            }
                            if g.w > 0 && g.h > 0 {
                                let gx = pen_x + g.xoff as f32 * scale;
                                let gy = *y + g.yoff as f32 * scale;
                                let gw = g.w as f32 * scale;
                                let gh = g.h as f32 * scale;
                                let u0 = g.x as f32 / ATLAS_W as f32;
                                let v0 = g.y as f32 / ATLAS_H as f32;
                                let u1 = (g.x + g.w) as f32 / ATLAS_W as f32;
                                let v1 = (g.y + g.h) as f32 / ATLAS_H as f32;
                                self.push_quad(
                                    ProgKind::Alpha,
                                    self.font_tex,
                                    gx,
                                    gy,
                                    gw,
                                    gh,
                                    u0,
                                    v0,
                                    u1,
                                    v1,
                                    *color,
                                    *color,
                                );
                            }
                            pen_x += adv;
                        } else {
                            pen_x += size * 0.5;
                        }
                    }
                }
            }
        }

        unsafe {
            (self.gl.viewport)(0, 0, win_w as c_int, win_h as c_int);
            (self.gl.clear_color)(
                dl.bg[0] as f32 / 255.0,
                dl.bg[1] as f32 / 255.0,
                dl.bg[2] as f32 / 255.0,
                dl.bg[3] as f32 / 255.0,
            );
            (self.gl.clear)(GL_COLOR_BUFFER_BIT);
            (self.gl.enable)(GL_BLEND);
            (self.gl.blend_func_sep)(
                GL_SRC_ALPHA,
                GL_ONE_MINUS_SRC_ALPHA,
                GL_ONE,
                GL_ONE_MINUS_SRC_ALPHA,
            );

            if self.verts.is_empty() {
                return;
            }

            self.vbo_idx ^= 1;
            (self.gl.bind_buffer)(GL_ARRAY_BUFFER, self.vbos[self.vbo_idx]);
            let byte_len = (self.verts.len() * std::mem::size_of::<BatchVert>()) as isize;
            (self.gl.buffer_data)(
                GL_ARRAY_BUFFER,
                byte_len,
                self.verts.as_ptr() as *const c_void,
                GL_STREAM_DRAW,
            );

            let stride = std::mem::size_of::<BatchVert>() as c_int;
            (self.gl.enable_vertex_attrib)(0);
            (self.gl.enable_vertex_attrib)(1);
            (self.gl.enable_vertex_attrib)(2);
            (self.gl.enable_vertex_attrib)(3);
            (self.gl.enable_vertex_attrib)(4);
            (self.gl.enable_vertex_attrib)(5);
            (self.gl.vertex_attrib_ptr)(0, 2, GL_FLOAT, 0, stride, ptr::null());
            (self.gl.vertex_attrib_ptr)(1, 2, GL_FLOAT, 0, stride, 8 as *const c_void);
            (self.gl.vertex_attrib_ptr)(2, 4, GL_UNSIGNED_BYTE, 1, stride, 16 as *const c_void);
            (self.gl.vertex_attrib_ptr)(3, 4, GL_UNSIGNED_BYTE, 1, stride, 20 as *const c_void);
            (self.gl.vertex_attrib_ptr)(4, 4, GL_FLOAT, 0, stride, 24 as *const c_void);
            (self.gl.vertex_attrib_ptr)(5, 2, GL_FLOAT, 0, stride, 40 as *const c_void);
            (self.gl.active_texture)(GL_TEXTURE0);

            let mut active_prog = None;
            let mut active_tex = 0u32;
            for run in &self.runs {
                if active_prog != Some(run.prog) {
                    let p = match run.prog {
                        ProgKind::Solid => self.solid_prog,
                        ProgKind::Alpha => self.alpha_prog,
                        ProgKind::Rgba => self.rgba_prog,
                        ProgKind::Sdf => self.sdf_prog,
                        ProgKind::RoundedTex => self.rounded_tex_prog,
                    };
                    (self.gl.use_program)(p);
                    active_prog = Some(run.prog);
                }
                if run.tex != 0 && active_tex != run.tex {
                    (self.gl.bind_texture)(GL_TEXTURE_2D, run.tex);
                    active_tex = run.tex;
                }
                (self.gl.draw_arrays)(GL_TRIANGLES, run.first, run.count);
            }
        }
    }

    /// Reads back the rendered GLES2 framebuffer as top-down RGBA bytes (for visual tests).
    pub fn read_pixels_rgba(&self, win_w: u32, win_h: u32) -> Vec<u8> {
        let mut buf = vec![0u8; (win_w * win_h * 4) as usize];
        unsafe {
            (self.gl.read_pixels)(
                0,
                0,
                win_w as c_int,
                win_h as c_int,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                buf.as_mut_ptr() as *mut c_void,
            );
        }
        // Flip vertically from GL bottom-left origin to top-left PNG origin.
        let row_bytes = (win_w * 4) as usize;
        let mut flipped = vec![0u8; buf.len()];
        for y in 0..win_h as usize {
            let src_y = win_h as usize - 1 - y;
            flipped[y * row_bytes..(y + 1) * row_bytes]
                .copy_from_slice(&buf[src_y * row_bytes..(src_y + 1) * row_bytes]);
        }
        flipped
    }

    #[allow(clippy::too_many_arguments)]
    fn push_quad(
        &mut self,
        prog: ProgKind,
        tex: c_uint,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        top: Color,
        bot: Color,
    ) {
        if w <= 0.0 || h <= 0.0 || x + w < 0.0 || x > LOGICAL_W || y + h < 0.0 || y > LOGICAL_H {
            return;
        }
        let x0 = (x / LOGICAL_W) * 2.0 - 1.0;
        let y0 = 1.0 - (y / LOGICAL_H) * 2.0;
        let x1 = ((x + w) / LOGICAL_W) * 2.0 - 1.0;
        let y1 = 1.0 - ((y + h) / LOGICAL_H) * 2.0;

        let z = [0u8; 4];
        let p = [0.0f32; 4];
        let first = self.verts.len() as c_int;
        self.verts.push(BatchVert { x: x0, y: y0, u: u0, v: v0, col: top, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x1, y: y0, u: u1, v: v0, col: top, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x1, y: y1, u: u1, v: v1, col: bot, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x0, y: y0, u: u0, v: v0, col: top, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x1, y: y1, u: u1, v: v1, col: bot, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x0, y: y1, u: u0, v: v1, col: bot, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.append_run(prog, tex, first, 6);
    }

    fn push_horiz_quad(&mut self, x: f32, y: f32, w: f32, h: f32, left: Color, right: Color) {
        if w <= 0.0 || h <= 0.0 || x + w < 0.0 || x > LOGICAL_W || y + h < 0.0 || y > LOGICAL_H {
            return;
        }
        let x0 = (x / LOGICAL_W) * 2.0 - 1.0;
        let y0 = 1.0 - (y / LOGICAL_H) * 2.0;
        let x1 = ((x + w) / LOGICAL_W) * 2.0 - 1.0;
        let y1 = 1.0 - ((y + h) / LOGICAL_H) * 2.0;
        let z = [0u8; 4];
        let p = [0.0f32; 4];
        let first = self.verts.len() as c_int;
        self.verts.push(BatchVert { x: x0, y: y0, u: 0.0, v: 0.0, col: left, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x1, y: y0, u: 1.0, v: 0.0, col: right, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x1, y: y1, u: 1.0, v: 1.0, col: right, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x0, y: y0, u: 0.0, v: 0.0, col: left, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x1, y: y1, u: 1.0, v: 1.0, col: right, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.verts.push(BatchVert { x: x0, y: y1, u: 0.0, v: 1.0, col: left, stroke: z, params: p, lx: 0.0, ly: 0.0 });
        self.append_run(ProgKind::Solid, 0, first, 6);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_sdf_quad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Color,
        stroke: Color,
        sw_or_neg_blur: f32,
        pad: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let qx = x - pad;
        let qy = y - pad;
        let qw = w + pad * 2.0;
        let qh = h + pad * 2.0;
        if qx + qw < 0.0 || qx > LOGICAL_W || qy + qh < 0.0 || qy > LOGICAL_H {
            return;
        }
        let x0 = (qx / LOGICAL_W) * 2.0 - 1.0;
        let y0 = 1.0 - (qy / LOGICAL_H) * 2.0;
        let x1 = ((qx + qw) / LOGICAL_W) * 2.0 - 1.0;
        let y1 = 1.0 - ((qy + qh) / LOGICAL_H) * 2.0;
        let hw = w * 0.5;
        let hh = h * 0.5;
        let lhw = hw + pad;
        let lhh = hh + pad;
        let params = [hw, hh, radius.max(0.0), sw_or_neg_blur];
        let first = self.verts.len() as c_int;
        self.verts.push(BatchVert { x: x0, y: y0, u: 0.0, v: 0.0, col: fill, stroke, params, lx: -lhw, ly: -lhh });
        self.verts.push(BatchVert { x: x1, y: y0, u: 1.0, v: 0.0, col: fill, stroke, params, lx: lhw, ly: -lhh });
        self.verts.push(BatchVert { x: x1, y: y1, u: 1.0, v: 1.0, col: fill, stroke, params, lx: lhw, ly: lhh });
        self.verts.push(BatchVert { x: x0, y: y0, u: 0.0, v: 0.0, col: fill, stroke, params, lx: -lhw, ly: -lhh });
        self.verts.push(BatchVert { x: x1, y: y1, u: 1.0, v: 1.0, col: fill, stroke, params, lx: lhw, ly: lhh });
        self.verts.push(BatchVert { x: x0, y: y1, u: 0.0, v: 1.0, col: fill, stroke, params, lx: -lhw, ly: lhh });
        self.append_run(ProgKind::Sdf, 0, first, 6);
    }

    #[allow(clippy::too_many_arguments)]
    fn push_rounded_tex_quad(
        &mut self,
        tex: c_uint,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        tint: Color,
    ) {
        if w <= 0.0 || h <= 0.0 || x + w < 0.0 || x > LOGICAL_W || y + h < 0.0 || y > LOGICAL_H {
            return;
        }
        let x0 = (x / LOGICAL_W) * 2.0 - 1.0;
        let y0 = 1.0 - (y / LOGICAL_H) * 2.0;
        let x1 = ((x + w) / LOGICAL_W) * 2.0 - 1.0;
        let y1 = 1.0 - ((y + h) / LOGICAL_H) * 2.0;
        let hw = w * 0.5;
        let hh = h * 0.5;
        let z = [0u8; 4];
        let params = [hw, hh, radius.max(0.0), 0.0];
        let first = self.verts.len() as c_int;
        self.verts.push(BatchVert { x: x0, y: y0, u: 0.0, v: 0.0, col: tint, stroke: z, params, lx: -hw, ly: -hh });
        self.verts.push(BatchVert { x: x1, y: y0, u: 1.0, v: 0.0, col: tint, stroke: z, params, lx: hw, ly: -hh });
        self.verts.push(BatchVert { x: x1, y: y1, u: 1.0, v: 1.0, col: tint, stroke: z, params, lx: hw, ly: hh });
        self.verts.push(BatchVert { x: x0, y: y0, u: 0.0, v: 0.0, col: tint, stroke: z, params, lx: -hw, ly: -hh });
        self.verts.push(BatchVert { x: x1, y: y1, u: 1.0, v: 1.0, col: tint, stroke: z, params, lx: hw, ly: hh });
        self.verts.push(BatchVert { x: x0, y: y1, u: 0.0, v: 1.0, col: tint, stroke: z, params, lx: -hw, ly: hh });
        self.append_run(ProgKind::RoundedTex, tex, first, 6);
    }

    fn append_run(&mut self, prog: ProgKind, tex: c_uint, first: c_int, count: c_int) {
        if let Some(last) = self.runs.last_mut() {
            if last.prog == prog && last.tex == tex {
                last.count += count;
                return;
            }
        }
        self.runs.push(DrawRun {
            prog,
            tex,
            first,
            count,
        });
    }
}

fn compile_program(gl: &GlFfi, vs_src: &str, fs_src: &str) -> c_uint {
    unsafe {
        let vs = (gl.create_shader)(GL_VERTEX_SHADER);
        let vs_c = CString::new(vs_src).unwrap();
        let vs_p = vs_c.as_ptr();
        (gl.shader_source)(vs, 1, &vs_p, ptr::null());
        (gl.compile_shader)(vs);

        let fs = (gl.create_shader)(GL_FRAGMENT_SHADER);
        let fs_c = CString::new(fs_src).unwrap();
        let fs_p = fs_c.as_ptr();
        (gl.shader_source)(fs, 1, &fs_p, ptr::null());
        (gl.compile_shader)(fs);

        let prog = (gl.create_program)();
        (gl.attach_shader)(prog, vs);
        (gl.attach_shader)(prog, fs);
        let a_pos = CString::new("a_pos").unwrap();
        let a_uv = CString::new("a_uv").unwrap();
        let a_col = CString::new("a_col").unwrap();
        let a_stroke = CString::new("a_stroke").unwrap();
        let a_params = CString::new("a_params").unwrap();
        let a_local = CString::new("a_local").unwrap();
        (gl.bind_attrib_loc)(prog, 0, a_pos.as_ptr());
        (gl.bind_attrib_loc)(prog, 1, a_uv.as_ptr());
        (gl.bind_attrib_loc)(prog, 2, a_col.as_ptr());
        (gl.bind_attrib_loc)(prog, 3, a_stroke.as_ptr());
        (gl.bind_attrib_loc)(prog, 4, a_params.as_ptr());
        (gl.bind_attrib_loc)(prog, 5, a_local.as_ptr());
        (gl.link_program)(prog);

        let u_tex = CString::new("u_tex").unwrap();
        let loc = (gl.get_uniform_loc)(prog, u_tex.as_ptr());
        if loc >= 0 {
            (gl.use_program)(prog);
            (gl.uniform_1i)(loc, 0);
        }
        prog
    }
}

fn upload_texture(gl: &GlFfi, w: u32, h: u32, fmt: c_uint, data: &[u8]) -> c_uint {
    let mut tex = 0u32;
    unsafe {
        (gl.gen_textures)(1, &mut tex);
        (gl.bind_texture)(GL_TEXTURE_2D, tex);
        (gl.pixel_store_i)(GL_UNPACK_ALIGNMENT, 1);
        (gl.tex_param_i)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        (gl.tex_param_i)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        (gl.tex_param_i)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        (gl.tex_param_i)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        (gl.tex_image_2d)(
            GL_TEXTURE_2D,
            0,
            fmt as c_int,
            w as c_int,
            h as c_int,
            0,
            fmt,
            GL_UNSIGNED_BYTE,
            data.as_ptr() as *const c_void,
        );
    }
    tex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_webos_remote_keys_correctly() {
        assert_eq!(map_keycode(0, WEBOS_KEY_EXIT, false), Some(PlatformEvent::Quit));
        assert_eq!(
            map_keycode(482, 0, false),
            Some(PlatformEvent::Key { key: RemoteKey::Back, repeat: false })
        );
        assert_eq!(
            map_keycode(489, 0, false),
            Some(PlatformEvent::Key { key: RemoteKey::Blue, repeat: false })
        );
        assert_eq!(
            map_keycode(0, WEBOS_KEY_BACK, false),
            Some(PlatformEvent::Key { key: RemoteKey::Back, repeat: false })
        );
    }
}

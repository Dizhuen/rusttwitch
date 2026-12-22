//! OpenGL ES 2.0 2D batch renderer for LG webOS 3.5 ARM Mali-400 MP / Mali-450 (RFD 0001 C3).
//!
//! - Resolves GLES2 symbols via `dlsym(libGLESv2.so.2)` first, falling back to `SDL_GL_GetProcAddress`.
//! - Compiles 3 Mali-400 sanitized GLSL ES 1.00 programs (`solid`, `alpha`, `rgba`).
//! - Uses double-buffered VBO + IBO (`GL_UNSIGNED_SHORT`, `<= 65_535` vertices per batch).
//! - Preserves `alpha = 0` video punch-through via `glBlendFuncSeparate(SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ONE_MINUS_SRC_ALPHA)`.
//! - Supports `glTexSubImage2D` for animated 7TV emotes without reallocating textures.

#![cfg(unix)]

use std::ffi::{CStr, CString, c_char, c_float, c_int, c_uint, c_void};
use std::time::Instant;
use twitch_render::{
    ALPHA_FRAG_GLSL100, BATCH_VERT_GLSL100, BatchVert, DrawList, LOGICAL_HEIGHT, LOGICAL_WIDTH,
    RGBA_FRAG_GLSL100, SOLID_FRAG_GLSL100, ShaderKind, TextureRef,
    font_atlas::{FONT_ATLAS_HEIGHT, FONT_ATLAS_WIDTH, decode_font_atlas_alpha},
    generate_circle_atlas_alpha,
    icon_atlas::{ICON_ATLAS_HEIGHT, ICON_ATLAS_WIDTH, decode_icon_atlas_rgba},
    sanitize_gles100_shader_for_mali400, tessellate, translate_es2_internal_format,
};

const GL_TRIANGLES: c_uint = 0x0004;
const GL_UNSIGNED_BYTE: c_uint = 0x1401;
const GL_UNSIGNED_SHORT: c_uint = 0x1403;
const GL_FLOAT: c_uint = 0x1406;
const GL_ALPHA: c_uint = 0x1906;
const GL_RGBA: c_uint = 0x1908;
const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_TEXTURE_MAG_FILTER: c_uint = 0x2800;
const GL_TEXTURE_MIN_FILTER: c_uint = 0x2801;
const GL_TEXTURE_WRAP_S: c_uint = 0x2802;
const GL_TEXTURE_WRAP_T: c_uint = 0x2803;
const GL_LINEAR: c_int = 0x2601;
const GL_CLAMP_TO_EDGE: c_int = 0x812F;
const GL_TEXTURE0: c_uint = 0x84C0;
const GL_ARRAY_BUFFER: c_uint = 0x8892;
const GL_ELEMENT_ARRAY_BUFFER: c_uint = 0x8893;
const GL_STREAM_DRAW: c_uint = 0x88E0;
const GL_FRAGMENT_SHADER: c_uint = 0x8B30;
const GL_VERTEX_SHADER: c_uint = 0x8B31;
const GL_COMPILE_STATUS: c_uint = 0x8B81;
const GL_LINK_STATUS: c_uint = 0x8B82;
const GL_BLEND: c_uint = 0x0BE2;
const GL_SCISSOR_TEST: c_uint = 0x0C11;
const GL_DEPTH_TEST: c_uint = 0x0B71;
const GL_CULL_FACE: c_uint = 0x0B44;
const GL_ONE: c_uint = 1;
const GL_SRC_ALPHA: c_uint = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: c_uint = 0x0303;
const GL_COLOR_BUFFER_BIT: c_uint = 0x0000_4000;
const GL_UNPACK_ALIGNMENT: c_uint = 0x0CF5;
const GL_VENDOR: c_uint = 0x1F00;
const GL_RENDERER: c_uint = 0x1F01;
const GL_VERSION: c_uint = 0x1F02;

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

pub type GetProcAddrFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;

struct GlProcs {
    _lib: *mut c_void,
    viewport: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    scissor: unsafe extern "C" fn(c_int, c_int, c_int, c_int),
    enable: unsafe extern "C" fn(c_uint),
    disable: unsafe extern "C" fn(c_uint),
    blend_func: unsafe extern "C" fn(c_uint, c_uint),
    blend_func_separate: Option<unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint)>,
    clear_color: unsafe extern "C" fn(c_float, c_float, c_float, c_float),
    clear: unsafe extern "C" fn(c_uint),
    get_error: unsafe extern "C" fn() -> c_uint,
    get_string: unsafe extern "C" fn(c_uint) -> *const c_char,
    pixel_storei: unsafe extern "C" fn(c_uint, c_int),
    gen_textures: unsafe extern "C" fn(c_int, *mut c_uint),
    delete_textures: unsafe extern "C" fn(c_int, *const c_uint),
    active_texture: unsafe extern "C" fn(c_uint),
    bind_texture: unsafe extern "C" fn(c_uint, c_uint),
    tex_parameteri: unsafe extern "C" fn(c_uint, c_uint, c_int),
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
    gen_buffers: unsafe extern "C" fn(c_int, *mut c_uint),
    delete_buffers: unsafe extern "C" fn(c_int, *const c_uint),
    bind_buffer: unsafe extern "C" fn(c_uint, c_uint),
    buffer_data: unsafe extern "C" fn(c_uint, isize, *const c_void, c_uint),
    create_shader: unsafe extern "C" fn(c_uint) -> c_uint,
    shader_source: unsafe extern "C" fn(c_uint, c_int, *const *const c_char, *const c_int),
    compile_shader: unsafe extern "C" fn(c_uint),
    get_shaderiv: unsafe extern "C" fn(c_uint, c_uint, *mut c_int),
    get_shader_info_log: unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char),
    delete_shader: unsafe extern "C" fn(c_uint),
    create_program: unsafe extern "C" fn() -> c_uint,
    attach_shader: unsafe extern "C" fn(c_uint, c_uint),
    bind_attrib_location: unsafe extern "C" fn(c_uint, c_uint, *const c_char),
    link_program: unsafe extern "C" fn(c_uint),
    get_programiv: unsafe extern "C" fn(c_uint, c_uint, *mut c_int),
    get_program_info_log: unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char),
    delete_program: unsafe extern "C" fn(c_uint),
    use_program: unsafe extern "C" fn(c_uint),
    get_uniform_location: unsafe extern "C" fn(c_uint, *const c_char) -> c_int,
    uniform1i: unsafe extern "C" fn(c_int, c_int),
    uniform2f: unsafe extern "C" fn(c_int, c_float, c_float),
    enable_vertex_attrib_array: unsafe extern "C" fn(c_uint),
    vertex_attrib_pointer: unsafe extern "C" fn(c_uint, c_int, c_uint, u8, c_int, *const c_void),
    draw_elements: unsafe extern "C" fn(c_uint, c_int, c_uint, *const c_void),
}

impl GlProcs {
    unsafe fn load(fallback_get_proc: Option<GetProcAddrFn>) -> Result<Self, String> {
        unsafe {
            let mut handle = std::ptr::null_mut();
            for lib in ["libGLESv2.so.2", "libGLESv2.so"] {
                let c_lib = CString::new(lib).map_err(|e| e.to_string())?;
                handle = dlopen(c_lib.as_ptr(), 1);
                if !handle.is_null() {
                    break;
                }
            }
            if handle.is_null() && fallback_get_proc.is_none() {
                return Err(
                    "libGLESv2.so.2 not found and no SDL_GL_GetProcAddress fallback".into(),
                );
            }

            let resolve = |name: &str| -> Result<*mut c_void, String> {
                let cs = CString::new(name).map_err(|e| e.to_string())?;
                let mut ptr = if !handle.is_null() {
                    dlsym(handle, cs.as_ptr())
                } else {
                    std::ptr::null_mut()
                };
                if ptr.is_null()
                    && let Some(get_proc) = fallback_get_proc
                {
                    ptr = get_proc(cs.as_ptr());
                }
                if ptr.is_null() {
                    return Err(format!("Missing GLES2 symbol: {name}"));
                }
                Ok(ptr)
            };

            macro_rules! gl_sym {
                ($name:expr, $ty:ty) => {
                    std::mem::transmute::<*mut c_void, $ty>(resolve($name)?)
                };
            }
            macro_rules! gl_opt {
                ($name:expr, $ty:ty) => {
                    resolve($name)
                        .ok()
                        .map(|p| std::mem::transmute::<*mut c_void, $ty>(p))
                };
            }

            Ok(Self {
                _lib: handle,
                viewport: gl_sym!(
                    "glViewport",
                    unsafe extern "C" fn(c_int, c_int, c_int, c_int)
                ),
                scissor: gl_sym!(
                    "glScissor",
                    unsafe extern "C" fn(c_int, c_int, c_int, c_int)
                ),
                enable: gl_sym!("glEnable", unsafe extern "C" fn(c_uint)),
                disable: gl_sym!("glDisable", unsafe extern "C" fn(c_uint)),
                blend_func: gl_sym!("glBlendFunc", unsafe extern "C" fn(c_uint, c_uint)),
                blend_func_separate: gl_opt!(
                    "glBlendFuncSeparate",
                    unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint)
                ),
                clear_color: gl_sym!(
                    "glClearColor",
                    unsafe extern "C" fn(c_float, c_float, c_float, c_float)
                ),
                clear: gl_sym!("glClear", unsafe extern "C" fn(c_uint)),
                get_error: gl_sym!("glGetError", unsafe extern "C" fn() -> c_uint),
                get_string: gl_sym!("glGetString", unsafe extern "C" fn(c_uint) -> *const c_char),
                pixel_storei: gl_sym!("glPixelStorei", unsafe extern "C" fn(c_uint, c_int)),
                gen_textures: gl_sym!("glGenTextures", unsafe extern "C" fn(c_int, *mut c_uint)),
                delete_textures: gl_sym!(
                    "glDeleteTextures",
                    unsafe extern "C" fn(c_int, *const c_uint)
                ),
                active_texture: gl_sym!("glActiveTexture", unsafe extern "C" fn(c_uint)),
                bind_texture: gl_sym!("glBindTexture", unsafe extern "C" fn(c_uint, c_uint)),
                tex_parameteri: gl_sym!(
                    "glTexParameteri",
                    unsafe extern "C" fn(c_uint, c_uint, c_int)
                ),
                tex_image_2d: gl_sym!(
                    "glTexImage2D",
                    unsafe extern "C" fn(
                        c_uint,
                        c_int,
                        c_int,
                        c_int,
                        c_int,
                        c_int,
                        c_uint,
                        c_uint,
                        *const c_void,
                    )
                ),
                tex_sub_image_2d: gl_sym!(
                    "glTexSubImage2D",
                    unsafe extern "C" fn(
                        c_uint,
                        c_int,
                        c_int,
                        c_int,
                        c_int,
                        c_int,
                        c_uint,
                        c_uint,
                        *const c_void,
                    )
                ),
                gen_buffers: gl_sym!("glGenBuffers", unsafe extern "C" fn(c_int, *mut c_uint)),
                delete_buffers: gl_sym!(
                    "glDeleteBuffers",
                    unsafe extern "C" fn(c_int, *const c_uint)
                ),
                bind_buffer: gl_sym!("glBindBuffer", unsafe extern "C" fn(c_uint, c_uint)),
                buffer_data: gl_sym!(
                    "glBufferData",
                    unsafe extern "C" fn(c_uint, isize, *const c_void, c_uint)
                ),
                create_shader: gl_sym!("glCreateShader", unsafe extern "C" fn(c_uint) -> c_uint),
                shader_source: gl_sym!(
                    "glShaderSource",
                    unsafe extern "C" fn(c_uint, c_int, *const *const c_char, *const c_int)
                ),
                compile_shader: gl_sym!("glCompileShader", unsafe extern "C" fn(c_uint)),
                get_shaderiv: gl_sym!(
                    "glGetShaderiv",
                    unsafe extern "C" fn(c_uint, c_uint, *mut c_int)
                ),
                get_shader_info_log: gl_sym!(
                    "glGetShaderInfoLog",
                    unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char)
                ),
                delete_shader: gl_sym!("glDeleteShader", unsafe extern "C" fn(c_uint)),
                create_program: gl_sym!("glCreateProgram", unsafe extern "C" fn() -> c_uint),
                attach_shader: gl_sym!("glAttachShader", unsafe extern "C" fn(c_uint, c_uint)),
                bind_attrib_location: gl_sym!(
                    "glBindAttribLocation",
                    unsafe extern "C" fn(c_uint, c_uint, *const c_char)
                ),
                link_program: gl_sym!("glLinkProgram", unsafe extern "C" fn(c_uint)),
                get_programiv: gl_sym!(
                    "glGetProgramiv",
                    unsafe extern "C" fn(c_uint, c_uint, *mut c_int)
                ),
                get_program_info_log: gl_sym!(
                    "glGetProgramInfoLog",
                    unsafe extern "C" fn(c_uint, c_int, *mut c_int, *mut c_char)
                ),
                delete_program: gl_sym!("glDeleteProgram", unsafe extern "C" fn(c_uint)),
                use_program: gl_sym!("glUseProgram", unsafe extern "C" fn(c_uint)),
                get_uniform_location: gl_sym!(
                    "glGetUniformLocation",
                    unsafe extern "C" fn(c_uint, *const c_char) -> c_int
                ),
                uniform1i: gl_sym!("glUniform1i", unsafe extern "C" fn(c_int, c_int)),
                uniform2f: gl_sym!("glUniform2f", unsafe extern "C" fn(c_int, c_float, c_float)),
                enable_vertex_attrib_array: gl_sym!(
                    "glEnableVertexAttribArray",
                    unsafe extern "C" fn(c_uint)
                ),
                vertex_attrib_pointer: gl_sym!(
                    "glVertexAttribPointer",
                    unsafe extern "C" fn(c_uint, c_int, c_uint, u8, c_int, *const c_void)
                ),
                draw_elements: gl_sym!(
                    "glDrawElements",
                    unsafe extern "C" fn(c_uint, c_int, c_uint, *const c_void)
                ),
            })
        }
    }
}

struct ShaderProgram {
    id: c_uint,
    u_viewport: c_int,
    u_tex: c_int,
}

/// Metrics returned by `Gles2Renderer::render_draw_list` for `FramePhaseProfiler`.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuRenderStats {
    pub tessellate_us: u64,
    pub gpu_upload_us: u64,
    pub gpu_draw_us: u64,
    pub batches: u32,
    pub draw_calls: u32,
    pub gl_error: u32,
}

/// Full OpenGL ES 2.0 2D batch renderer.
pub struct Gles2Renderer {
    gl: GlProcs,
    pub vendor: String,
    pub renderer: String,
    pub version: String,
    solid_prog: ShaderProgram,
    alpha_prog: ShaderProgram,
    rgba_prog: ShaderProgram,
    font_tex: c_uint,
    icon_tex: c_uint,
    circle_tex: c_uint,
    batch_vbos: [c_uint; 2],
    batch_ibos: [c_uint; 2],
    ring_idx: usize,
}

impl Gles2Renderer {
    pub fn try_init(fallback_get_proc: Option<GetProcAddrFn>) -> Result<Self, String> {
        unsafe {
            let gl = GlProcs::load(fallback_get_proc)?;
            let read_gl_str = |en: c_uint| -> String {
                let ptr = (gl.get_string)(en);
                if ptr.is_null() {
                    "unknown".into()
                } else {
                    CStr::from_ptr(ptr).to_string_lossy().into_owned()
                }
            };
            let vendor = read_gl_str(GL_VENDOR);
            let renderer = read_gl_str(GL_RENDERER);
            let version = read_gl_str(GL_VERSION);

            let solid_prog = compile_program(&gl, BATCH_VERT_GLSL100, SOLID_FRAG_GLSL100, false)?;
            let alpha_prog = compile_program(&gl, BATCH_VERT_GLSL100, ALPHA_FRAG_GLSL100, true)?;
            let rgba_prog = compile_program(&gl, BATCH_VERT_GLSL100, RGBA_FRAG_GLSL100, true)?;

            let font_alpha = decode_font_atlas_alpha();
            let font_tex = upload_texture_2d(
                &gl,
                FONT_ATLAS_WIDTH as i32,
                FONT_ATLAS_HEIGHT as i32,
                GL_ALPHA,
                &font_alpha,
            );
            let icon_rgba = decode_icon_atlas_rgba();
            let icon_tex = upload_texture_2d(
                &gl,
                ICON_ATLAS_WIDTH as i32,
                ICON_ATLAS_HEIGHT as i32,
                GL_RGBA,
                &icon_rgba,
            );
            let circle_alpha = generate_circle_atlas_alpha();
            let circle_tex = upload_texture_2d(&gl, 64, 64, GL_ALPHA, &circle_alpha);

            let mut batch_vbos = [0u32; 2];
            let mut batch_ibos = [0u32; 2];
            (gl.gen_buffers)(2, batch_vbos.as_mut_ptr());
            (gl.gen_buffers)(2, batch_ibos.as_mut_ptr());

            let err = (gl.get_error)();
            if err != 0 {
                twitch_core::rtw_warn!("gles2", "Post-init glGetError = 0x{err:04x}");
            }

            Ok(Self {
                gl,
                vendor,
                renderer,
                version,
                solid_prog,
                alpha_prog,
                rgba_prog,
                font_tex,
                icon_tex,
                circle_tex,
                batch_vbos,
                batch_ibos,
                ring_idx: 0,
            })
        }
    }

    /// Uploads a new RGBA texture (translating sized ES3 formats to ES2 `GL_RGBA`).
    pub fn create_rgba_texture(&self, width: i32, height: i32, rgba: &[u8]) -> u32 {
        unsafe { upload_texture_2d(&self.gl, width, height, GL_RGBA, rgba) }
    }

    /// Updates a sub-rectangle of an existing `GL_RGBA` texture via `glTexSubImage2D` (7TV emotes).
    pub fn update_rgba_subtexture(
        &self,
        tex_id: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        rgba: &[u8],
    ) {
        unsafe {
            (self.gl.bind_texture)(GL_TEXTURE_2D, tex_id);
            (self.gl.pixel_storei)(GL_UNPACK_ALIGNMENT, 1);
            (self.gl.tex_sub_image_2d)(
                GL_TEXTURE_2D,
                0,
                x,
                y,
                width,
                height,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                rgba.as_ptr().cast(),
            );
        }
    }

    pub fn delete_texture(&self, tex_id: u32) {
        if tex_id != 0 {
            unsafe {
                (self.gl.delete_textures)(1, &tex_id);
            }
        }
    }

    /// Tessellates and submits `list` to the active GLES 2.0 framebuffer.
    pub fn render_draw_list(
        &mut self,
        list: &DrawList,
        fb_width: i32,
        fb_height: i32,
    ) -> GpuRenderStats {
        if fb_width <= 0 || fb_height <= 0 {
            return GpuRenderStats::default();
        }
        let t_tess = Instant::now();
        let batches = tessellate(list);
        let tessellate_us = t_tess.elapsed().as_micros() as u64;

        let mut stats = GpuRenderStats {
            tessellate_us,
            batches: batches.len() as u32,
            ..Default::default()
        };

        unsafe {
            (self.gl.viewport)(0, 0, fb_width, fb_height);
            (self.gl.disable)(GL_DEPTH_TEST);
            (self.gl.disable)(GL_CULL_FACE);
            (self.gl.disable)(GL_SCISSOR_TEST);
            (self.gl.enable)(GL_BLEND);
            if let Some(sep) = self.gl.blend_func_separate {
                sep(
                    GL_SRC_ALPHA,
                    GL_ONE_MINUS_SRC_ALPHA,
                    GL_ONE,
                    GL_ONE_MINUS_SRC_ALPHA,
                );
            } else {
                (self.gl.blend_func)(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA);
            }

            let [cr, cg, cb, ca] = list.clear_color.to_f32_rgba();
            (self.gl.clear_color)(cr, cg, cb, ca);
            (self.gl.clear)(GL_COLOR_BUFFER_BIT);

            let stride = std::mem::size_of::<BatchVert>() as c_int;
            let scale_x = fb_width as f32 / LOGICAL_WIDTH;
            let scale_y = fb_height as f32 / LOGICAL_HEIGHT;

            for batch in &batches {
                let vbo = self.batch_vbos[self.ring_idx];
                let ibo = self.batch_ibos[self.ring_idx];
                self.ring_idx = (self.ring_idx + 1) % 2;

                let t_up = Instant::now();
                (self.gl.bind_buffer)(GL_ARRAY_BUFFER, vbo);
                (self.gl.buffer_data)(
                    GL_ARRAY_BUFFER,
                    std::mem::size_of_val(batch.verts.as_slice()) as isize,
                    batch.verts.as_ptr().cast(),
                    GL_STREAM_DRAW,
                );
                (self.gl.bind_buffer)(GL_ELEMENT_ARRAY_BUFFER, ibo);
                (self.gl.buffer_data)(
                    GL_ELEMENT_ARRAY_BUFFER,
                    std::mem::size_of_val(batch.indices.as_slice()) as isize,
                    batch.indices.as_ptr().cast(),
                    GL_STREAM_DRAW,
                );
                stats.gpu_upload_us += t_up.elapsed().as_micros() as u64;

                let t_draw = Instant::now();
                (self.gl.enable_vertex_attrib_array)(0);
                (self.gl.enable_vertex_attrib_array)(1);
                (self.gl.enable_vertex_attrib_array)(2);
                (self.gl.vertex_attrib_pointer)(0, 2, GL_FLOAT, 0, stride, std::ptr::null());
                (self.gl.vertex_attrib_pointer)(1, 2, GL_FLOAT, 0, stride, 8usize as *const c_void);
                (self.gl.vertex_attrib_pointer)(
                    2,
                    4,
                    GL_UNSIGNED_BYTE,
                    1,
                    stride,
                    16usize as *const c_void,
                );

                let mut active_shader: Option<ShaderKind> = None;
                let mut active_tex: Option<c_uint> = None;
                let mut scissor_enabled = false;

                for run in &batch.runs {
                    if active_shader != Some(run.shader) {
                        let prog = match run.shader {
                            ShaderKind::Solid => &self.solid_prog,
                            ShaderKind::Alpha => &self.alpha_prog,
                            ShaderKind::Rgba => &self.rgba_prog,
                        };
                        (self.gl.use_program)(prog.id);
                        (self.gl.uniform2f)(prog.u_viewport, LOGICAL_WIDTH, LOGICAL_HEIGHT);
                        if prog.u_tex >= 0 {
                            (self.gl.uniform1i)(prog.u_tex, 0);
                        }
                        active_shader = Some(run.shader);
                    }

                    let tex_id = match run.texture {
                        TextureRef::None => 0,
                        TextureRef::FontAtlas => self.font_tex,
                        TextureRef::IconAtlas => self.icon_tex,
                        TextureRef::CircleAtlas => self.circle_tex,
                        TextureRef::External(id) => id,
                    };
                    if tex_id != 0 && active_tex != Some(tex_id) {
                        (self.gl.active_texture)(GL_TEXTURE0);
                        (self.gl.bind_texture)(GL_TEXTURE_2D, tex_id);
                        active_tex = Some(tex_id);
                    }

                    match run.clip {
                        Some(c) => {
                            if !scissor_enabled {
                                (self.gl.enable)(GL_SCISSOR_TEST);
                                scissor_enabled = true;
                            }
                            let sx = (c.x as f32 * scale_x).floor() as c_int;
                            let sw = (c.w as f32 * scale_x).ceil() as c_int;
                            let sh = (c.h as f32 * scale_y).ceil() as c_int;
                            let sy = fb_height
                                - (c.y.saturating_add(c.h) as f32 * scale_y).ceil() as c_int;
                            (self.gl.scissor)(sx.max(0), sy.max(0), sw.max(0), sh.max(0));
                        }
                        None => {
                            if scissor_enabled {
                                (self.gl.disable)(GL_SCISSOR_TEST);
                                scissor_enabled = false;
                            }
                        }
                    }

                    let byte_offset =
                        (run.index_offset as usize * std::mem::size_of::<u16>()) as *const c_void;
                    (self.gl.draw_elements)(
                        GL_TRIANGLES,
                        run.index_count as c_int,
                        GL_UNSIGNED_SHORT,
                        byte_offset,
                    );
                    stats.draw_calls += 1;
                }

                if scissor_enabled {
                    (self.gl.disable)(GL_SCISSOR_TEST);
                }
                stats.gpu_draw_us += t_draw.elapsed().as_micros() as u64;
            }

            stats.gl_error = (self.gl.get_error)();
        }

        stats
    }
}

impl Drop for Gles2Renderer {
    fn drop(&mut self) {
        unsafe {
            let texs = [self.font_tex, self.icon_tex, self.circle_tex];
            (self.gl.delete_textures)(3, texs.as_ptr());
            (self.gl.delete_buffers)(2, self.batch_vbos.as_ptr());
            (self.gl.delete_buffers)(2, self.batch_ibos.as_ptr());
            (self.gl.delete_program)(self.solid_prog.id);
            (self.gl.delete_program)(self.alpha_prog.id);
            (self.gl.delete_program)(self.rgba_prog.id);
        }
    }
}

unsafe fn upload_texture_2d(
    gl: &GlProcs,
    width: i32,
    height: i32,
    format: c_uint,
    pixels: &[u8],
) -> c_uint {
    unsafe {
        let mut tex = 0u32;
        (gl.gen_textures)(1, &mut tex);
        (gl.bind_texture)(GL_TEXTURE_2D, tex);
        (gl.pixel_storei)(GL_UNPACK_ALIGNMENT, 1);
        (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        (gl.tex_parameteri)(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        let es2_fmt = translate_es2_internal_format(format);
        (gl.tex_image_2d)(
            GL_TEXTURE_2D,
            0,
            es2_fmt as c_int,
            width,
            height,
            0,
            es2_fmt,
            GL_UNSIGNED_BYTE,
            pixels.as_ptr().cast(),
        );
        tex
    }
}

unsafe fn compile_shader(gl: &GlProcs, stage: c_uint, src: &str) -> Result<c_uint, String> {
    unsafe {
        let sanitized = sanitize_gles100_shader_for_mali400(src);
        let c_src = CString::new(sanitized).map_err(|e| e.to_string())?;
        let shader = (gl.create_shader)(stage);
        let ptr = c_src.as_ptr();
        (gl.shader_source)(shader, 1, &ptr, std::ptr::null());
        (gl.compile_shader)(shader);
        let mut ok: c_int = 0;
        (gl.get_shaderiv)(shader, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut log_buf = [0u8; 512];
            let mut log_len: c_int = 0;
            (gl.get_shader_info_log)(
                shader,
                log_buf.len() as c_int,
                &mut log_len,
                log_buf.as_mut_ptr().cast(),
            );
            (gl.delete_shader)(shader);
            let msg = String::from_utf8_lossy(&log_buf[..log_len.max(0) as usize]).into_owned();
            return Err(format!("GLES2 shader compile failed: {msg}"));
        }
        Ok(shader)
    }
}

unsafe fn compile_program(
    gl: &GlProcs,
    vert_src: &str,
    frag_src: &str,
    has_tex: bool,
) -> Result<ShaderProgram, String> {
    unsafe {
        let vs = compile_shader(gl, GL_VERTEX_SHADER, vert_src)?;
        let fs = match compile_shader(gl, GL_FRAGMENT_SHADER, frag_src) {
            Ok(s) => s,
            Err(e) => {
                (gl.delete_shader)(vs);
                return Err(e);
            }
        };
        let prog = (gl.create_program)();
        (gl.attach_shader)(prog, vs);
        (gl.attach_shader)(prog, fs);

        let a_pos = CString::new("a_pos").unwrap();
        let a_uv = CString::new("a_uv").unwrap();
        let a_col = CString::new("a_col").unwrap();
        (gl.bind_attrib_location)(prog, 0, a_pos.as_ptr());
        (gl.bind_attrib_location)(prog, 1, a_uv.as_ptr());
        (gl.bind_attrib_location)(prog, 2, a_col.as_ptr());

        (gl.link_program)(prog);
        (gl.delete_shader)(vs);
        (gl.delete_shader)(fs);

        let mut ok: c_int = 0;
        (gl.get_programiv)(prog, GL_LINK_STATUS, &mut ok);
        if ok == 0 {
            let mut log_buf = [0u8; 512];
            let mut log_len: c_int = 0;
            (gl.get_program_info_log)(
                prog,
                log_buf.len() as c_int,
                &mut log_len,
                log_buf.as_mut_ptr().cast(),
            );
            (gl.delete_program)(prog);
            let msg = String::from_utf8_lossy(&log_buf[..log_len.max(0) as usize]).into_owned();
            return Err(format!("GLES2 program link failed: {msg}"));
        }

        let u_vp_name = CString::new("u_viewport").unwrap();
        let u_viewport = (gl.get_uniform_location)(prog, u_vp_name.as_ptr());
        let u_tex = if has_tex {
            let u_tex_name = CString::new("u_tex").unwrap();
            (gl.get_uniform_location)(prog, u_tex_name.as_ptr())
        } else {
            -1
        };

        Ok(ShaderProgram {
            id: prog,
            u_viewport,
            u_tex,
        })
    }
}

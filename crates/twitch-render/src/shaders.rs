//! GLSL ES 1.00 shaders for LG webOS 3.5 ARM Mali-400 MP / Mali-450.
//!
//! Every shader strictly obeys Mali-400 invariants (RFD 0001 C3):
//! - `#ifdef GL_FRAGMENT_PRECISION_HIGH` (never `&& GL_FRAGMENT_PRECISION_HIGH == 1`, avoiding `P0001`).
//! - No `#version 300`, no `#define GL_*`.
//! - Straight alpha output matching `glBlendFuncSeparate(SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ONE_MINUS_SRC_ALPHA)`.

/// Shared 2D vertex shader converting logical `1280x720` top-left pixel coordinates to NDC.
pub const BATCH_VERT_GLSL100: &str = r#"attribute vec2 a_pos;
attribute vec2 a_uv;
attribute vec4 a_col;
uniform vec2 u_viewport;
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    vec2 ndc = (a_pos / max(u_viewport, vec2(1.0))) * 2.0 - 1.0;
    gl_Position = vec4(ndc.x, -ndc.y, 0.0, 1.0);
    v_uv = a_uv;
    v_col = a_col;
}
"#;

/// Solid / vertex-gradient fragment shader (no texture sampling).
pub const SOLID_FRAG_GLSL100: &str = r#"#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    gl_FragColor = v_col;
}
"#;

/// `GL_ALPHA` texture fragment shader (used for `font_tex` and `circle_tex`).
pub const ALPHA_FRAG_GLSL100: &str = r#"#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform sampler2D u_tex;
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    float a = texture2D(u_tex, v_uv).a;
    gl_FragColor = vec4(v_col.rgb, v_col.a * a);
}
"#;

/// `GL_RGBA` texture fragment shader (used for `icon_tex`, 7TV emotes, and stream thumbnails).
pub const RGBA_FRAG_GLSL100: &str = r#"#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
uniform sampler2D u_tex;
varying vec2 v_uv;
varying vec4 v_col;
void main() {
    vec4 tex = texture2D(u_tex, v_uv);
    gl_FragColor = tex * v_col;
}
"#;

/// GLSL ES 1.00 fragment shader for 7TV Paints using strict `GL_CLAMP_TO_EDGE` + `fract()`
/// (no NPOT `GL_REPEAT`), straight alpha contract, and `u_bg_pos`/`u_bg_size`/`u_canvas_repeat`.
pub const PAINT_PROG_FRAG_GLSL100: &str = r#"precision mediump float;
uniform sampler2D u_glyph_tex;
uniform sampler2D u_paint_lut;
uniform vec2 u_bg_pos;
uniform vec2 u_bg_size;
uniform float u_canvas_repeat;
varying vec2 v_glyph_uv;
varying vec2 v_paint_uv;
void main() {
    float alpha = texture2D(u_glyph_tex, v_glyph_uv).a;
    vec2 uv = (v_paint_uv - u_bg_pos) / max(u_bg_size, vec2(0.0001));
    if (u_canvas_repeat > 0.5) {
        uv = fract(uv);
    } else {
        uv = clamp(uv, 0.0, 1.0);
    }
    vec4 paint = texture2D(u_paint_lut, uv);
    gl_FragColor = vec4(paint.rgb, paint.a * alpha);
}
"#;

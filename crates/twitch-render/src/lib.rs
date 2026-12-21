/// VRAM budget constants for LG webOS 3.5 Mali-400 MP (RFD 0001 C3 & RFD 0003 P3-C3).
pub const TOTAL_VRAM_BUDGET_BYTES: usize = 48 * 1024 * 1024;
pub const EMOTE_POOL_BYTES: usize = 15 * 1024 * 1024 + 768 * 1024; // 15.75 MiB
pub const PAINT_LUT_BYTES: usize = 256 * 1024; // 0.25 MiB carved from 16.00 MiB pool
pub const THUMBNAIL_LRU_BYTES: usize = 20 * 1024 * 1024; // 20.00 MiB
pub const MALI_TILE_RESERVE_BYTES: usize = 471_040; // ~0.46 MiB untouched

/// Sanitizes GLSL ES 1.00 shaders for Mali-400 MP to avoid preprocessor error `P0001`
/// (`#if defined(GL_FRAGMENT_PRECISION_HIGH) && GL_FRAGMENT_PRECISION_HIGH == 1`).
pub fn sanitize_gles100_shader_for_mali400(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("#version 300") {
            continue;
        }
        if trimmed.contains("GL_FRAGMENT_PRECISION_HIGH") && trimmed.contains("&&") {
            out.push_str("#ifdef GL_FRAGMENT_PRECISION_HIGH\n");
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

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

/// `u16`-indexed batch vertex limit for Mali-400 MP (no `GL_OES_element_index_uint`).
pub const MAX_BATCH_VERTICES_U16: usize = 65_535;

pub fn vram_pools_within_budget() -> bool {
    EMOTE_POOL_BYTES + PAINT_LUT_BYTES + THUMBNAIL_LRU_BYTES + MALI_TILE_RESERVE_BYTES
        <= TOTAL_VRAM_BUDGET_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mali400_sanitizer_eliminates_p0001_pattern() {
        let bad = "#if defined(GL_FRAGMENT_PRECISION_HIGH) && GL_FRAGMENT_PRECISION_HIGH == 1\nprecision highp float;\n#endif\n";
        let fixed = sanitize_gles100_shader_for_mali400(bad);
        assert!(!fixed.contains("&&"));
        assert!(fixed.contains("#ifdef GL_FRAGMENT_PRECISION_HIGH"));
    }

    #[test]
    fn vram_budget_invariant_holds() {
        assert!(vram_pools_within_budget());
        assert_eq!(EMOTE_POOL_BYTES + PAINT_LUT_BYTES, 16 * 1024 * 1024);
    }
}

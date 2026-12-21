pub mod font_atlas;
pub mod icon_atlas;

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

    #[test]
    fn font_atlas_fits_1mib_and_contains_latin_cyrillic_and_symbols() {
        let alpha = font_atlas::decode_font_atlas_alpha();
        let expected = (font_atlas::FONT_ATLAS_WIDTH * font_atlas::FONT_ATLAS_HEIGHT) as usize;
        assert_eq!(alpha.len(), expected);
        assert!(expected <= 1024 * 1024);
        assert_eq!(font_atlas::FONT_ATLAS_WIDTH, 1024);
        const { assert!(font_atlas::FONT_ATLAS_HEIGHT <= 1024) };

        let w = font_atlas::FONT_ATLAS_WIDTH as usize;
        let samples = [
            'A', 'z', '0', 'А', 'Я', 'а', 'я', 'Ё', 'ё', 'І', 'ї', 'Є', 'Ґ', 'Ў', '—', '«', '»',
            '✓', '₽',
        ];
        for ch in samples {
            for bold in [false, true] {
                let g = font_atlas::find_glyph(ch, bold)
                    .unwrap_or_else(|| panic!("missing glyph {ch:?} (bold={bold})"));
                assert_eq!(g.bold, bold, "expected native bold={bold} glyph for {ch:?}");
                assert!(g.w > 0 && g.h > 0, "empty bbox for {ch:?} (bold={bold})");
                let mut lit = 0usize;
                for dy in 0..g.h as usize {
                    for dx in 0..g.w as usize {
                        let px = alpha[(g.y as usize + dy) * w + (g.x as usize + dx)];
                        if px > 0 {
                            lit += 1;
                        }
                    }
                }
                assert!(lit > 0, "no visible pixels for {ch:?} (bold={bold})");
            }
        }
    }

    #[test]
    fn icon_atlas_has_47_visible_in_bounds_icons() {
        let rgba = icon_atlas::decode_icon_atlas_rgba();
        assert_eq!(rgba.len(), 655_360);
        assert_eq!(rgba.len(), icon_atlas::ICON_ATLAS_RGBA_BYTES);
        assert_eq!(icon_atlas::ICON_ATLAS_WIDTH, 512);
        assert_eq!(icon_atlas::ICON_ATLAS_HEIGHT, 320);
        assert_eq!(icon_atlas::IconKind::ALL.len(), 47);

        let w = icon_atlas::ICON_ATLAS_WIDTH as usize;
        let h = icon_atlas::ICON_ATLAS_HEIGHT as usize;
        for &kind in icon_atlas::IconKind::ALL {
            let r = icon_atlas::icon_rect(kind);
            assert!(r.w > 0 && r.h > 0, "empty rect for {kind:?}");
            assert!(
                r.x as usize + r.w as usize <= w && r.y as usize + r.h as usize <= h,
                "out-of-bounds rect for {kind:?}: {r:?}"
            );
            let mut visible = 0usize;
            for dy in 0..r.h as usize {
                for dx in 0..r.w as usize {
                    let off = ((r.y as usize + dy) * w + (r.x as usize + dx)) * 4;
                    if rgba[off + 3] > 0 {
                        visible += 1;
                    }
                }
            }
            assert!(visible > 0, "icon {kind:?} has no visible alpha>0 pixels");
        }
    }
}

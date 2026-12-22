//! Deterministic `1280x720` RGBA8888 software renderer & zero-dependency PNG encoder.
//!
//! Used for headless CI verification of:
//! - TV layout, Cyrillic glyph rendering, and 47-icon atlas rendering.
//! - Exact `alpha == 0` video punch-through verification in Player mode (RFD 0001 C3).

use crate::draw::{
    Color, DrawCmd, DrawList, LOGICAL_HEIGHT, LOGICAL_WIDTH, ShaderKind, TextureRef,
    generate_circle_atlas_alpha,
};
use crate::font_atlas::{FONT_ATLAS_HEIGHT, FONT_ATLAS_WIDTH, decode_font_atlas_alpha};
use crate::icon_atlas::{ICON_ATLAS_HEIGHT, ICON_ATLAS_WIDTH, decode_icon_atlas_rgba};

pub const FRAME_W: usize = LOGICAL_WIDTH as usize;
pub const FRAME_H: usize = LOGICAL_HEIGHT as usize;

/// Cached CPU-side decoded atlases for fast software rendering.
pub struct SoftwareRenderer {
    font_alpha: Vec<u8>,
    icon_rgba: Vec<u8>,
    circle_alpha: Vec<u8>,
}

impl SoftwareRenderer {
    pub fn new() -> Self {
        Self {
            font_alpha: decode_font_atlas_alpha(),
            icon_rgba: decode_icon_atlas_rgba(),
            circle_alpha: generate_circle_atlas_alpha(),
        }
    }

    /// Renders `list` into a `1280 * 720 * 4` straight-alpha RGBA8888 buffer.
    pub fn render_to_rgba(&self, list: &DrawList) -> Vec<u8> {
        let mut fb = vec![0u8; FRAME_W * FRAME_H * 4];
        let clear = list.clear_color.to_bytes();
        if clear != [0, 0, 0, 0] {
            for px in fb.as_chunks_mut::<4>().0 {
                *px = clear;
            }
        }

        for cmd in &list.commands {
            let DrawCmd::Quad {
                rect,
                uv,
                colors,
                shader,
                texture,
                clip,
            } = *cmd;

            if !rect.is_finite() {
                continue;
            }
            let mut x0 = rect.x.floor() as i32;
            let mut y0 = rect.y.floor() as i32;
            let mut x1 = rect.right().ceil() as i32;
            let mut y1 = rect.bottom().ceil() as i32;

            if let Some(c) = clip {
                x0 = x0.max(c.x);
                y0 = y0.max(c.y);
                x1 = x1.min(c.x.saturating_add(c.w));
                y1 = y1.min(c.y.saturating_add(c.h));
            }
            x0 = x0.clamp(0, FRAME_W as i32);
            y0 = y0.clamp(0, FRAME_H as i32);
            x1 = x1.clamp(0, FRAME_W as i32);
            y1 = y1.clamp(0, FRAME_H as i32);
            if x0 >= x1 || y0 >= y1 || rect.w <= 0.0 || rect.h <= 0.0 {
                continue;
            }

            let inv_w = 1.0 / rect.w;
            let inv_h = 1.0 / rect.h;
            let [u0, v0, u1, v1] = uv;

            for py in y0..y1 {
                let ty = ((py as f32 + 0.5 - rect.y) * inv_h).clamp(0.0, 1.0);
                let v = v0 + (v1 - v0) * ty;
                let row_off = py as usize * FRAME_W * 4;

                for px in x0..x1 {
                    let tx = ((px as f32 + 0.5 - rect.x) * inv_w).clamp(0.0, 1.0);
                    let u = u0 + (u1 - u0) * tx;

                    let base_col = bilerp_color(colors, tx, ty);
                    let src = match (shader, texture) {
                        (ShaderKind::Solid, _) => base_col,
                        (ShaderKind::Alpha, TextureRef::FontAtlas) => {
                            let a = sample_alpha(
                                &self.font_alpha,
                                FONT_ATLAS_WIDTH as usize,
                                FONT_ATLAS_HEIGHT as usize,
                                u,
                                v,
                            );
                            Color::rgba(base_col.r, base_col.g, base_col.b, mul_u8(base_col.a, a))
                        }
                        (ShaderKind::Alpha, TextureRef::CircleAtlas) => {
                            let a = sample_alpha(&self.circle_alpha, 64, 64, u, v);
                            Color::rgba(base_col.r, base_col.g, base_col.b, mul_u8(base_col.a, a))
                        }
                        (ShaderKind::Rgba, TextureRef::IconAtlas) => {
                            let t = sample_rgba(
                                &self.icon_rgba,
                                ICON_ATLAS_WIDTH as usize,
                                ICON_ATLAS_HEIGHT as usize,
                                u,
                                v,
                            );
                            Color::rgba(
                                mul_u8(t.r, base_col.r),
                                mul_u8(t.g, base_col.g),
                                mul_u8(t.b, base_col.b),
                                mul_u8(t.a, base_col.a),
                            )
                        }
                        _ => base_col,
                    };

                    if src.a == 0 {
                        continue;
                    }
                    let off = row_off + px as usize * 4;
                    blend_over_separate(&mut fb[off..off + 4], src);
                }
            }
        }
        fb
    }

    pub fn render_to_png(&self, list: &DrawList) -> Vec<u8> {
        let rgba = self.render_to_rgba(list);
        encode_png_rgba(&rgba, FRAME_W as u32, FRAME_H as u32)
    }
}

impl Default for SoftwareRenderer {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn mul_u8(a: u8, b: u8) -> u8 {
    ((u16::from(a) * u16::from(b) + 127) / 255) as u8
}

#[inline]
fn bilerp_color(c: [Color; 4], tx: f32, ty: f32) -> Color {
    if c[0] == c[1] && c[0] == c[2] && c[0] == c[3] {
        return c[0];
    }
    let lerp = |a: u8, b: u8, t: f32| -> f32 { f32::from(a) + (f32::from(b) - f32::from(a)) * t };
    let r = lerp(
        lerp(c[0].r, c[1].r, tx).round() as u8,
        lerp(c[3].r, c[2].r, tx).round() as u8,
        ty,
    );
    let g = lerp(
        lerp(c[0].g, c[1].g, tx).round() as u8,
        lerp(c[3].g, c[2].g, tx).round() as u8,
        ty,
    );
    let b = lerp(
        lerp(c[0].b, c[1].b, tx).round() as u8,
        lerp(c[3].b, c[2].b, tx).round() as u8,
        ty,
    );
    let a = lerp(
        lerp(c[0].a, c[1].a, tx).round() as u8,
        lerp(c[3].a, c[2].a, tx).round() as u8,
        ty,
    );
    Color::rgba(
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
        a.clamp(0.0, 255.0) as u8,
    )
}

#[inline]
fn sample_alpha(buf: &[u8], w: usize, h: usize, u: f32, v: f32) -> u8 {
    let sx = ((u * w as f32).floor() as isize).clamp(0, w as isize - 1) as usize;
    let sy = ((v * h as f32).floor() as isize).clamp(0, h as isize - 1) as usize;
    buf[sy * w + sx]
}

#[inline]
fn sample_rgba(buf: &[u8], w: usize, h: usize, u: f32, v: f32) -> Color {
    let sx = ((u * w as f32).floor() as isize).clamp(0, w as isize - 1) as usize;
    let sy = ((v * h as f32).floor() as isize).clamp(0, h as isize - 1) as usize;
    let off = (sy * w + sx) * 4;
    Color::rgba(buf[off], buf[off + 1], buf[off + 2], buf[off + 3])
}

/// Exact CPU match for `glBlendFuncSeparate(SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ONE_MINUS_SRC_ALPHA)`.
#[inline]
fn blend_over_separate(dst: &mut [u8], src: Color) {
    if src.a == 255 {
        dst[0] = src.r;
        dst[1] = src.g;
        dst[2] = src.b;
        dst[3] = 255;
        return;
    }
    let sa = u16::from(src.a);
    let inv = 255 - sa;
    dst[0] = ((u16::from(src.r) * sa + u16::from(dst[0]) * inv + 127) / 255) as u8;
    dst[1] = ((u16::from(src.g) * sa + u16::from(dst[1]) * inv + 127) / 255) as u8;
    dst[2] = ((u16::from(src.b) * sa + u16::from(dst[2]) * inv + 127) / 255) as u8;
    dst[3] = (sa + (u16::from(dst[3]) * inv + 127) / 255).min(255) as u8;
}

/// Zero-dependency PNG encoder using uncompressed zlib store blocks.
pub fn encode_png_rgba(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let row_bytes = (width as usize)
        .checked_mul(4)
        .expect("PNG row_bytes overflow");
    let expected_len = row_bytes
        .checked_mul(height as usize)
        .expect("PNG buffer length overflow");
    assert_eq!(rgba.len(), expected_len);

    let mut raw = Vec::with_capacity((row_bytes + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter type 0 (None)
        raw.extend_from_slice(&rgba[y * row_bytes..(y + 1) * row_bytes]);
    }
    let zlib = zlib_store(&raw);

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut out, b"IHDR", &ihdr);
    write_png_chunk(&mut out, b"IDAT", &zlib);
    write_png_chunk(&mut out, b"IEND", &[]);
    out
}

fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + (data.len() / 65535 + 1) * 5 + 6);
    out.push(0x78);
    out.push(0x01);
    let mut offset = 0usize;
    while offset < data.len() {
        let len = (data.len() - offset).min(65_535);
        let is_final = offset + len >= data.len();
        out.push(if is_final { 1 } else { 0 });
        let len_u16 = len as u16;
        out.extend_from_slice(&len_u16.to_le_bytes());
        out.extend_from_slice(&(!len_u16).to_le_bytes());
        out.extend_from_slice(&data[offset..offset + len]);
        offset += len;
    }
    if data.is_empty() {
        out.extend_from_slice(&[1, 0, 0, 0xFF, 0xFF]);
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    (s2 << 16) | s1
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let c = crc32(&out[start..]);
    out.extend_from_slice(&c.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Rect;
    use crate::icon_atlas::IconKind;

    #[test]
    fn renders_punch_through_alpha_zero_and_valid_png() {
        let renderer = SoftwareRenderer::new();
        let mut dl = DrawList::new(Color::TRANSPARENT);
        dl.rounded_rect(
            Rect::new(20.0, 20.0, 240.0, 60.0),
            12.0,
            Color::rgba(24, 24, 27, 230),
        );
        dl.draw_icon(
            IconKind::TwitchLogo,
            Rect::new(32.0, 32.0, 32.0, 32.0),
            Color::WHITE,
        );
        dl.draw_text("RustTwitch Привет", 72.0, 34.0, 22.0, true, Color::WHITE);

        let rgba = renderer.render_to_rgba(&dl);
        assert_eq!(rgba.len(), FRAME_W * FRAME_H * 4);
        // Center of screen (640, 360) must remain strictly transparent (alpha == 0) for Starfish video.
        let center_off = (360 * FRAME_W + 640) * 4;
        assert_eq!(&rgba[center_off..center_off + 4], &[0, 0, 0, 0]);
        // Top-left panel pixel (100, 40) must be visibly drawn.
        let panel_off = (40 * FRAME_W + 100) * 4;
        assert!(rgba[panel_off + 3] > 200);

        let png = encode_png_rgba(&rgba, FRAME_W as u32, FRAME_H as u32);
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    }

    #[test]
    fn clip_rect_near_i32_max_does_not_overflow() {
        let renderer = SoftwareRenderer::new();
        let mut dl = DrawList::new(Color::TRANSPARENT);
        dl.commands.push(DrawCmd::Quad {
            rect: Rect::new(0.0, 0.0, 32.0, 32.0),
            uv: [0.0, 0.0, 1.0, 1.0],
            colors: [Color::WHITE; 4],
            shader: ShaderKind::Solid,
            texture: TextureRef::None,
            clip: Some(crate::draw::ClipRect {
                x: i32::MAX - 4,
                y: i32::MAX - 4,
                w: 100,
                h: 100,
            }),
        });
        let rgba = renderer.render_to_rgba(&dl);
        assert_eq!(rgba.len(), FRAME_W * FRAME_H * 4);
    }
}

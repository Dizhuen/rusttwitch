//! Zero-dependency software RGBA renderer + PNG encoder for offline CI screen verification.

use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::font_atlas::{decode_atlas_alpha, find_glyph, ATLAS_W, BAKED_SIZE};
use crate::icon_atlas::{decode_icon_atlas, icon_uv, ICON_ATLAS_H, ICON_ATLAS_W};
use crate::{Color, DrawCmd, DrawList, LOGICAL_H, LOGICAL_W};

pub fn render_to_png(dl: &DrawList, out_path: &Path) -> std::io::Result<()> {
    let w = LOGICAL_W as usize;
    let h = LOGICAL_H as usize;
    let mut fb = vec![0u8; w * h * 4];
    for px in fb.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&dl.bg);
    }
    let font_alpha = decode_atlas_alpha();
    let icon_rgba = decode_icon_atlas();

    for cmd in &dl.cmds {
        match cmd {
            DrawCmd::RoundedRect {
                x,
                y,
                w: rw,
                h: rh,
                radius,
                fill,
                stroke,
                stroke_w,
            } => {
                draw_sdf_rounded(&mut fb, w, h, *x, *y, *rw, *rh, *radius, *fill, *stroke, *stroke_w);
            }
            DrawCmd::ShadowRect {
                x,
                y,
                w: rw,
                h: rh,
                radius,
                blur,
                color,
            } => {
                draw_sdf_shadow(&mut fb, w, h, *x, *y, *rw, *rh, *radius, *blur, *color);
            }
            DrawCmd::HorizGradientRect {
                x,
                y,
                w: rw,
                h: rh,
                left,
                right,
                ..
            } => {
                let x0 = (*x).max(0.0) as usize;
                let y0 = (*y).max(0.0) as usize;
                let x1 = ((*x + *rw).min(w as f32)).max(0.0) as usize;
                let y1 = ((*y + *rh).min(h as f32)).max(0.0) as usize;
                let denom = (x1.saturating_sub(x0)).max(1) as f32;
                for px in x0..x1 {
                    let t = (px - x0) as f32 / denom;
                    let col = [
                        (left[0] as f32 + (right[0] as f32 - left[0] as f32) * t) as u8,
                        (left[1] as f32 + (right[1] as f32 - left[1] as f32) * t) as u8,
                        (left[2] as f32 + (right[2] as f32 - left[2] as f32) * t) as u8,
                        (left[3] as f32 + (right[3] as f32 - left[3] as f32) * t) as u8,
                    ];
                    for py in y0..y1 {
                        blend_px(&mut fb[(py * w + px) * 4..][..4], col);
                    }
                }
            }
            DrawCmd::GradientRect {
                x,
                y,
                w: rw,
                h: rh,
                top,
                bot,
                ..
            } => {
                let x0 = (*x).max(0.0) as usize;
                let y0 = (*y).max(0.0) as usize;
                let x1 = ((*x + *rw).min(w as f32)).max(0.0) as usize;
                let y1 = ((*y + *rh).min(h as f32)).max(0.0) as usize;
                let denom = (y1.saturating_sub(y0)).max(1) as f32;
                for py in y0..y1 {
                    let t = (py - y0) as f32 / denom;
                    let col = [
                        (top[0] as f32 + (bot[0] as f32 - top[0] as f32) * t) as u8,
                        (top[1] as f32 + (bot[1] as f32 - top[1] as f32) * t) as u8,
                        (top[2] as f32 + (bot[2] as f32 - top[2] as f32) * t) as u8,
                        (top[3] as f32 + (bot[3] as f32 - top[3] as f32) * t) as u8,
                    ];
                    for px in x0..x1 {
                        blend_px(&mut fb[(py * w + px) * 4..][..4], col);
                    }
                }
            }
            DrawCmd::Circle { cx, cy, r, color } => {
                let x0 = (*cx - *r).max(0.0) as usize;
                let y0 = (*cy - *r).max(0.0) as usize;
                let x1 = (*cx + *r).min(w as f32) as usize;
                let y1 = (*cy + *r).min(h as f32) as usize;
                let r2 = r * r;
                for py in y0..y1 {
                    for px in x0..x1 {
                        let dx = px as f32 - cx;
                        let dy = py as f32 - cy;
                        if dx * dx + dy * dy <= r2 {
                            blend_px(&mut fb[(py * w + px) * 4..][..4], *color);
                        }
                    }
                }
            }
            DrawCmd::Icon {
                kind,
                x,
                y,
                size,
                tint,
            } => {
                let (u0, v0, u1, v1) = icon_uv(*kind);
                let dst_x0 = (*x).max(0.0) as usize;
                let dst_y0 = (*y).max(0.0) as usize;
                let dst_x1 = ((*x + *size).min(w as f32)).max(0.0) as usize;
                let dst_y1 = ((*y + *size).min(h as f32)).max(0.0) as usize;
                for py in dst_y0..dst_y1 {
                    let ty = (py as f32 - y) / size.max(1.0);
                    let sv = ((v0 + (v1 - v0) * ty) * ICON_ATLAS_H as f32) as usize;
                    let sv = sv.min(ICON_ATLAS_H as usize - 1);
                    for px in dst_x0..dst_x1 {
                        let tx = (px as f32 - x) / size.max(1.0);
                        let su = ((u0 + (u1 - u0) * tx) * ICON_ATLAS_W as f32) as usize;
                        let su = su.min(ICON_ATLAS_W as usize - 1);
                        let si = (sv * ICON_ATLAS_W as usize + su) * 4;
                        let src = [
                            ((icon_rgba[si] as u16 * tint[0] as u16) / 255) as u8,
                            ((icon_rgba[si + 1] as u16 * tint[1] as u16) / 255) as u8,
                            ((icon_rgba[si + 2] as u16 * tint[2] as u16) / 255) as u8,
                            ((icon_rgba[si + 3] as u16 * tint[3] as u16) / 255) as u8,
                        ];
                        blend_px(&mut fb[(py * w + px) * 4..][..4], src);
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
                let limit_x = max_w.map(|mw| *x + mw).unwrap_or(LOGICAL_W);
                for ch in text.chars() {
                    if let Some(g) = find_glyph(ch, *bold) {
                        let adv = (g.adv_16 as f32 / 16.0) * scale;
                        if pen_x + adv > limit_x {
                            break;
                        }
                        if g.w > 0 && g.h > 0 {
                            let gx = pen_x + g.xoff as f32 * scale;
                            let gy = *y + g.yoff as f32 * scale;
                            let gw = g.w as f32 * scale;
                            let gh = g.h as f32 * scale;
                            let x0 = gx.max(0.0) as usize;
                            let y0 = gy.max(0.0) as usize;
                            let x1 = (gx + gw).min(w as f32).max(0.0) as usize;
                            let y1 = (gy + gh).min(h as f32).max(0.0) as usize;
                            for py in y0..y1 {
                                let ty = (py as f32 - gy) / gh.max(1.0);
                                let sy = g.y as usize + ((ty * g.h as f32) as usize).min(g.h as usize - 1);
                                for px in x0..x1 {
                                    let tx = (px as f32 - gx) / gw.max(1.0);
                                    let sx = g.x as usize + ((tx * g.w as f32) as usize).min(g.w as usize - 1);
                                    let a = font_alpha[sy * ATLAS_W as usize + sx];
                                    if a > 0 {
                                        let eff_a = ((a as u16 * color[3] as u16) / 255) as u8;
                                        blend_px(&mut fb[(py * w + px) * 4..][..4], [color[0], color[1], color[2], eff_a]);
                                    }
                                }
                            }
                        }
                        pen_x += adv;
                    } else {
                        pen_x += size * 0.5;
                    }
                }
            }
            DrawCmd::Image { x, y, w: rw, h: rh, .. } => {
                // Placeholder card fill in offline software mode
                fill_rect(&mut fb, w, h, *x, *y, *rw, *rh, [40, 34, 58, 255]);
            }
        }
    }

    write_uncompressed_png(out_path, w as u32, h as u32, &fb)
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(fb: &mut [u8], w: usize, h: usize, x: f32, y: f32, rw: f32, rh: f32, col: Color) {
    let x0 = x.max(0.0) as usize;
    let y0 = y.max(0.0) as usize;
    let x1 = (x + rw).min(w as f32).max(0.0) as usize;
    let y1 = (y + rh).min(h as f32).max(0.0) as usize;
    for py in y0..y1 {
        for px in x0..x1 {
            blend_px(&mut fb[(py * w + px) * 4..][..4], col);
        }
    }
}

fn blend_px(dst: &mut [u8], src: Color) {
    let a = src[3] as u16;
    if a == 0 {
        return;
    }
    if a == 255 {
        dst.copy_from_slice(&src);
        return;
    }
    let inv = 255 - a;
    dst[0] = ((src[0] as u16 * a + dst[0] as u16 * inv) / 255) as u8;
    dst[1] = ((src[1] as u16 * a + dst[1] as u16 * inv) / 255) as u8;
    dst[2] = ((src[2] as u16 * a + dst[2] as u16 * inv) / 255) as u8;
    dst[3] = (a + (dst[3] as u16 * inv) / 255).min(255) as u8;
}

/// Minimal valid PNG writer using stored zlib blocks (zero external crates).
pub fn write_uncompressed_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> std::io::Result<()> {
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0); // filter type None
        let row_start = y * w as usize * 4;
        raw.extend_from_slice(&rgba[row_start..row_start + w as usize * 4]);
    }

    // Stored zlib stream
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut pos = 0;
    while pos < raw.len() {
        let end = (pos + 65535).min(raw.len());
        let is_last = if end == raw.len() { 1u8 } else { 0u8 };
        let len = (end - pos) as u16;
        zlib.push(is_last);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..end]);
        pos = end;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut f = File::create(path)?;
    f.write_all(&out)
}

fn write_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for &b in tag.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn sd_rounded_box(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let out_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    qx.max(qy).min(0.0) + out_d - r
}

#[allow(clippy::too_many_arguments)]
fn draw_sdf_rounded(
    fb: &mut [u8],
    w: usize,
    h: usize,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    radius: f32,
    fill: Color,
    stroke: Color,
    stroke_w: f32,
) {
    if rw <= 0.0 || rh <= 0.0 {
        return;
    }
    let hw = rw * 0.5;
    let hh = rh * 0.5;
    let cx = x + hw;
    let cy = y + hh;
    let r = radius.min(hw).min(hh).max(0.0);
    let x0 = x.floor().max(0.0) as usize;
    let y0 = y.floor().max(0.0) as usize;
    let x1 = (x + rw).ceil().min(w as f32).max(0.0) as usize;
    let y1 = (y + rh).ceil().min(h as f32).max(0.0) as usize;
    for py in y0..y1 {
        for px in x0..x1 {
            let d = sd_rounded_box(px as f32 + 0.5 - cx, py as f32 + 0.5 - cy, hw, hh, r);
            if d > 1.0 {
                continue;
            }
            let aa = (0.75 - d).clamp(0.0, 1.0);
            if stroke_w > 0.0 && stroke[3] > 0 && d > -stroke_w {
                let col = [stroke[0], stroke[1], stroke[2], (stroke[3] as f32 * aa) as u8];
                blend_px(&mut fb[(py * w + px) * 4..][..4], col);
            } else if fill[3] > 0 {
                let col = [fill[0], fill[1], fill[2], (fill[3] as f32 * aa) as u8];
                blend_px(&mut fb[(py * w + px) * 4..][..4], col);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_sdf_shadow(
    fb: &mut [u8],
    w: usize,
    h: usize,
    x: f32,
    y: f32,
    rw: f32,
    rh: f32,
    radius: f32,
    blur: f32,
    color: Color,
) {
    if rw <= 0.0 || rh <= 0.0 || blur <= 0.5 || color[3] == 0 {
        return;
    }
    let hw = rw * 0.5;
    let hh = rh * 0.5;
    let cx = x + hw;
    let cy = y + hh;
    let r = radius.min(hw).min(hh).max(0.0);
    let x0 = (x - blur).floor().max(0.0) as usize;
    let y0 = (y - blur).floor().max(0.0) as usize;
    let x1 = (x + rw + blur).ceil().min(w as f32).max(0.0) as usize;
    let y1 = (y + rh + blur).ceil().min(h as f32).max(0.0) as usize;
    for py in y0..y1 {
        for px in x0..x1 {
            let d = sd_rounded_box(px as f32 + 0.5 - cx, py as f32 + 0.5 - cy, hw, hh, r);
            if d > blur {
                continue;
            }
            let t = ((blur - d) / (blur + 1.0)).clamp(0.0, 1.0);
            let a = (color[3] as f32 * t * t) as u8;
            if a > 0 {
                blend_px(&mut fb[(py * w + px) * 4..][..4], [color[0], color[1], color[2], a]);
            }
        }
    }
}

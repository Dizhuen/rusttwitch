//! Core 2D `1280x720` (1:1) `DrawList`, `u16`-indexed `QuadBatcher`, and `DrawRun` merger.
//!
//! Matches RFD 0001 C3:
//! - Logical coordinate space is `1280.0 x 720.0` (1:1 with LG webOS 3.5 LSM surface).
//! - `BatchVert` is 20 bytes (`pos: [f32; 2]`, `uv: [f32; 2]`, `col: [u8; 4]`).
//! - Quads use 4 vertices + 6 `u16` indices (`GL_UNSIGNED_SHORT`, no `GL_OES_element_index_uint`).
//! - Automatic batch flush whenever `verts.len() + 4 > MAX_BATCH_VERTICES_U16 (65_535)`.

use crate::MAX_BATCH_VERTICES_U16;
use crate::font_atlas::{BAKED_FONT_SIZE, FONT_ATLAS_HEIGHT, FONT_ATLAS_WIDTH, find_glyph};
use crate::icon_atlas::{ICON_ATLAS_HEIGHT, ICON_ATLAS_WIDTH, IconKind, icon_rect};

pub const LOGICAL_WIDTH: f32 = 1280.0;
pub const LOGICAL_HEIGHT: f32 = 720.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgba(255, 255, 255, 255);
    pub const BLACK: Self = Self::rgba(0, 0, 0, 255);

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    pub const fn to_bytes(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    pub fn to_f32_rgba(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.w.is_finite() && self.h.is_finite()
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    pub fn inset(self, d: f32) -> Self {
        Self {
            x: self.x + d,
            y: self.y + d,
            w: (self.w - 2.0 * d).max(0.0),
            h: (self.h - 2.0 * d).max(0.0),
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClipRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl From<Rect> for ClipRect {
    fn from(r: Rect) -> Self {
        Self {
            x: r.x.floor() as i32,
            y: r.y.floor() as i32,
            w: r.w.ceil().max(0.0) as i32,
            h: r.h.ceil().max(0.0) as i32,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderKind {
    Solid,
    Alpha,
    Rgba,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureRef {
    None,
    FontAtlas,
    IconAtlas,
    CircleAtlas,
    External(u32),
}

/// 20-byte interleaved vertex for `Gles2Renderer` (RFD 0001 C3).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BatchVert {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub col: [u8; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub enum DrawCmd {
    Quad {
        rect: Rect,
        uv: [f32; 4],
        colors: [Color; 4], // TL, TR, BR, BL
        shader: ShaderKind,
        texture: TextureRef,
        clip: Option<ClipRect>,
    },
}

/// High-level 2D command list emitted by `twitch-ui` each frame.
#[derive(Clone, Debug)]
pub struct DrawList {
    pub clear_color: Color,
    pub commands: Vec<DrawCmd>,
    clip_stack: Vec<Rect>,
}

impl DrawList {
    pub fn new(clear_color: Color) -> Self {
        Self {
            clear_color,
            commands: Vec::with_capacity(512),
            clip_stack: Vec::new(),
        }
    }

    pub fn reset(&mut self, clear_color: Color) {
        self.clear_color = clear_color;
        self.commands.clear();
        self.clip_stack.clear();
    }

    pub fn push_clip(&mut self, rect: Rect) {
        let next = match self.clip_stack.last() {
            Some(&top) => top.intersect(rect),
            None => rect,
        };
        self.clip_stack.push(next);
    }

    pub fn pop_clip(&mut self) {
        self.clip_stack.pop();
    }

    fn current_clip(&self) -> Option<ClipRect> {
        self.clip_stack.last().copied().map(ClipRect::from)
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 || color.a == 0 {
            return;
        }
        self.commands.push(DrawCmd::Quad {
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            colors: [color; 4],
            shader: ShaderKind::Solid,
            texture: TextureRef::None,
            clip: self.current_clip(),
        });
    }

    pub fn fill_rect_gradient_v(&mut self, rect: Rect, top: Color, bottom: Color) {
        if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.commands.push(DrawCmd::Quad {
            rect,
            uv: [0.0, 0.0, 1.0, 1.0],
            colors: [top, top, bottom, bottom],
            shader: ShaderKind::Solid,
            texture: TextureRef::None,
            clip: self.current_clip(),
        });
    }

    /// 9-slice rounded rectangle using the `64x64` `circle_tex` (`GL_ALPHA`) — zero `sqrt` per pixel.
    pub fn rounded_rect(&mut self, rect: Rect, radius: f32, color: Color) {
        if !rect.is_finite()
            || !radius.is_finite()
            || rect.w <= 0.0
            || rect.h <= 0.0
            || color.a == 0
        {
            return;
        }
        let r = radius.min(rect.w * 0.5).min(rect.h * 0.5).max(0.0);
        if r < 1.0 {
            self.fill_rect(rect, color);
            return;
        }
        let clip = self.current_clip();
        // 4 corners from circle_tex quadrants
        let corners = [
            (Rect::new(rect.x, rect.y, r, r), [0.0, 0.0, 0.5, 0.5]),
            (
                Rect::new(rect.right() - r, rect.y, r, r),
                [0.5, 0.0, 1.0, 0.5],
            ),
            (
                Rect::new(rect.right() - r, rect.bottom() - r, r, r),
                [0.5, 0.5, 1.0, 1.0],
            ),
            (
                Rect::new(rect.x, rect.bottom() - r, r, r),
                [0.0, 0.5, 0.5, 1.0],
            ),
        ];
        for (c_rect, uv) in corners {
            self.commands.push(DrawCmd::Quad {
                rect: c_rect,
                uv,
                colors: [color; 4],
                shader: ShaderKind::Alpha,
                texture: TextureRef::CircleAtlas,
                clip,
            });
        }
        // 3 solid center/side strips
        let mid_w = rect.w - 2.0 * r;
        let mid_h = rect.h - 2.0 * r;
        if mid_w > 0.0 {
            self.fill_rect(Rect::new(rect.x + r, rect.y, mid_w, rect.h), color);
        }
        if mid_h > 0.0 {
            self.fill_rect(Rect::new(rect.x, rect.y + r, r, mid_h), color);
            self.fill_rect(Rect::new(rect.right() - r, rect.y + r, r, mid_h), color);
        }
    }

    /// Draws an outlined rectangle (used for TV D-pad focus rings and badges).
    pub fn stroke_rect(&mut self, rect: Rect, thickness: f32, color: Color) {
        if !rect.is_finite()
            || !thickness.is_finite()
            || rect.w <= 0.0
            || rect.h <= 0.0
            || thickness <= 0.0
            || color.a == 0
        {
            return;
        }
        let t = thickness.min(rect.w * 0.5).min(rect.h * 0.5);
        self.fill_rect(Rect::new(rect.x, rect.y, rect.w, t), color);
        self.fill_rect(Rect::new(rect.x, rect.bottom() - t, rect.w, t), color);
        self.fill_rect(Rect::new(rect.x, rect.y + t, t, rect.h - 2.0 * t), color);
        self.fill_rect(
            Rect::new(rect.right() - t, rect.y + t, t, rect.h - 2.0 * t),
            color,
        );
    }

    pub fn draw_icon(&mut self, kind: IconKind, rect: Rect, tint: Color) {
        if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 || tint.a == 0 {
            return;
        }
        let ir = icon_rect(kind);
        let inv_w = 1.0 / ICON_ATLAS_WIDTH as f32;
        let inv_h = 1.0 / ICON_ATLAS_HEIGHT as f32;
        let uv = [
            f32::from(ir.x) * inv_w,
            f32::from(ir.y) * inv_h,
            f32::from(ir.x + ir.w) * inv_w,
            f32::from(ir.y + ir.h) * inv_h,
        ];
        self.commands.push(DrawCmd::Quad {
            rect,
            uv,
            colors: [tint; 4],
            shader: ShaderKind::Rgba,
            texture: TextureRef::IconAtlas,
            clip: self.current_clip(),
        });
    }

    pub fn draw_texture(&mut self, tex: TextureRef, rect: Rect, uv: [f32; 4], tint: Color) {
        if !rect.is_finite() || rect.w <= 0.0 || rect.h <= 0.0 || tint.a == 0 {
            return;
        }
        self.commands.push(DrawCmd::Quad {
            rect,
            uv,
            colors: [tint; 4],
            shader: ShaderKind::Rgba,
            texture: tex,
            clip: self.current_clip(),
        });
    }

    /// Measures single-line text width in logical `1280x720` pixels.
    pub fn measure_text(text: &str, font_size: f32, bold: bool) -> f32 {
        if !font_size.is_finite() || font_size <= 0.0 {
            return 0.0;
        }
        let scale = font_size / BAKED_FONT_SIZE;
        let mut width = 0.0f32;
        for ch in text.chars() {
            if let Some(g) = find_glyph(ch, bold).or_else(|| find_glyph('?', bold)) {
                width += (f32::from(g.adv_16) / 16.0) * scale;
            }
        }
        width
    }

    /// Draws single-line text with Cyrillic & Latin support from `font_atlas`.
    pub fn draw_text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        font_size: f32,
        bold: bool,
        color: Color,
    ) -> f32 {
        if text.is_empty()
            || color.a == 0
            || !x.is_finite()
            || !y.is_finite()
            || !font_size.is_finite()
            || font_size <= 0.0
        {
            return 0.0;
        }
        let scale = font_size / BAKED_FONT_SIZE;
        let inv_w = 1.0 / FONT_ATLAS_WIDTH as f32;
        let inv_h = 1.0 / FONT_ATLAS_HEIGHT as f32;
        let clip = self.current_clip();
        let mut pen_x = x;

        for ch in text.chars() {
            let Some(g) = find_glyph(ch, bold).or_else(|| find_glyph('?', bold)) else {
                continue;
            };
            if g.w > 0 && g.h > 0 {
                let gx = pen_x + f32::from(g.xoff) * scale;
                let gy = y + f32::from(g.yoff) * scale;
                let gw = f32::from(g.w) * scale;
                let gh = f32::from(g.h) * scale;
                let uv = [
                    f32::from(g.x) * inv_w,
                    f32::from(g.y) * inv_h,
                    f32::from(g.x + g.w) * inv_w,
                    f32::from(g.y + g.h) * inv_h,
                ];
                self.commands.push(DrawCmd::Quad {
                    rect: Rect::new(gx, gy, gw, gh),
                    uv,
                    colors: [color; 4],
                    shader: ShaderKind::Alpha,
                    texture: TextureRef::FontAtlas,
                    clip,
                });
            }
            pen_x += (f32::from(g.adv_16) / 16.0) * scale;
        }
        pen_x - x
    }

    /// Draws single-line text truncated with `…` if it exceeds `max_width`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_ellipsis(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        max_width: f32,
        font_size: f32,
        bold: bool,
        color: Color,
    ) -> f32 {
        if !max_width.is_finite()
            || max_width <= 0.0
            || !font_size.is_finite()
            || font_size <= 0.0
            || !x.is_finite()
            || !y.is_finite()
            || color.a == 0
        {
            return 0.0;
        }
        if Self::measure_text(text, font_size, bold) <= max_width {
            return self.draw_text(text, x, y, font_size, bold, color);
        }
        let ell = "...";
        let ell_w = Self::measure_text(ell, font_size, bold);
        let budget = (max_width - ell_w).max(0.0);
        let scale = font_size / BAKED_FONT_SIZE;
        let mut acc = 0.0f32;
        let mut cut = 0usize;
        for (idx, ch) in text.char_indices() {
            let adv = find_glyph(ch, bold)
                .or_else(|| find_glyph('?', bold))
                .map(|g| (f32::from(g.adv_16) / 16.0) * scale)
                .unwrap_or(0.0);
            if acc + adv > budget {
                break;
            }
            acc += adv;
            cut = idx + ch.len_utf8();
        }
        let mut truncated = String::with_capacity(cut + 3);
        truncated.push_str(&text[..cut]);
        truncated.push_str(ell);
        self.draw_text(&truncated, x, y, font_size, bold, color)
    }
}

/// Contiguous slice of `indices` sharing identical pipeline state (`shader`, `texture`, `clip`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawRun {
    pub shader: ShaderKind,
    pub texture: TextureRef,
    pub clip: Option<ClipRect>,
    pub index_offset: u32,
    pub index_count: u32,
}

/// One GPU submission batch guaranteed to satisfy `verts.len() <= MAX_BATCH_VERTICES_U16`.
#[derive(Clone, Debug, Default)]
pub struct DrawBatch {
    pub verts: Vec<BatchVert>,
    pub indices: Vec<u16>,
    pub runs: Vec<DrawRun>,
}

/// Tessellates a `DrawList` into one or more `u16`-indexed `DrawBatch` buffers with run merging.
pub fn tessellate(list: &DrawList) -> Vec<DrawBatch> {
    let mut batches: Vec<DrawBatch> = Vec::new();
    let mut current = DrawBatch {
        verts: Vec::with_capacity(list.commands.len().min(4096) * 4),
        indices: Vec::with_capacity(list.commands.len().min(4096) * 6),
        runs: Vec::with_capacity(32),
    };

    for cmd in &list.commands {
        let DrawCmd::Quad {
            rect,
            uv,
            colors,
            shader,
            texture,
            clip,
        } = *cmd;

        if current.verts.len() + 4 > MAX_BATCH_VERTICES_U16 {
            batches.push(current);
            current = DrawBatch {
                verts: Vec::with_capacity(4096),
                indices: Vec::with_capacity(6144),
                runs: Vec::with_capacity(16),
            };
        }

        let base = current.verts.len() as u16;
        let x0 = rect.x;
        let y0 = rect.y;
        let x1 = rect.right();
        let y1 = rect.bottom();
        let [u0, v0, u1, v1] = uv;

        current.verts.push(BatchVert {
            pos: [x0, y0],
            uv: [u0, v0],
            col: colors[0].to_bytes(),
        });
        current.verts.push(BatchVert {
            pos: [x1, y0],
            uv: [u1, v0],
            col: colors[1].to_bytes(),
        });
        current.verts.push(BatchVert {
            pos: [x1, y1],
            uv: [u1, v1],
            col: colors[2].to_bytes(),
        });
        current.verts.push(BatchVert {
            pos: [x0, y1],
            uv: [u0, v1],
            col: colors[3].to_bytes(),
        });

        let index_offset = current.indices.len() as u32;
        current
            .indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);

        if let Some(last) = current.runs.last_mut()
            && last.shader == shader
            && last.texture == texture
            && last.clip == clip
        {
            last.index_count += 6;
        } else {
            current.runs.push(DrawRun {
                shader,
                texture,
                clip,
                index_offset,
                index_count: 6,
            });
        }
    }

    if !current.indices.is_empty() {
        batches.push(current);
    }
    batches
}

/// Generates a `64x64` anti-aliased `GL_ALPHA` circle texture for 9-slice rounded rectangles.
pub fn generate_circle_atlas_alpha() -> Vec<u8> {
    const DIM: usize = 64;
    let mut out = vec![0u8; DIM * DIM];
    let center = (DIM as f32 - 1.0) * 0.5;
    let radius = center - 0.5;
    for y in 0..DIM {
        for x in 0..DIM {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let alpha = (radius + 0.5 - dist).clamp(0.0, 1.0);
            out[y * DIM + x] = (alpha * 255.0).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_vert_is_20_bytes_and_merges_runs() {
        assert_eq!(std::mem::size_of::<BatchVert>(), 20);
        let mut dl = DrawList::new(Color::TRANSPARENT);
        dl.fill_rect(Rect::new(0.0, 0.0, 100.0, 50.0), Color::WHITE);
        dl.fill_rect(Rect::new(120.0, 0.0, 100.0, 50.0), Color::rgb(145, 71, 255));
        let batches = tessellate(&dl);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].verts.len(), 8);
        assert_eq!(batches[0].indices.len(), 12);
        assert_eq!(batches[0].runs.len(), 1);
        assert_eq!(batches[0].runs[0].index_count, 12);
    }

    #[test]
    fn tessellate_splits_batches_at_u16_vertex_ceiling() {
        let mut dl = DrawList::new(Color::BLACK);
        // 17,000 quads = 68,000 vertices > 65,535 -> must split into 2 batches.
        for i in 0..17_000 {
            dl.fill_rect(Rect::new((i % 100) as f32, 0.0, 2.0, 2.0), Color::WHITE);
        }
        let batches = tessellate(&dl);
        assert_eq!(batches.len(), 2);
        for b in &batches {
            assert!(b.verts.len() <= MAX_BATCH_VERTICES_U16);
            assert_eq!(b.indices.len() % 6, 0);
        }
    }

    #[test]
    fn text_layout_handles_cyrillic_and_ellipsis() {
        let mut dl = DrawList::new(Color::BLACK);
        let w = dl.draw_text("Привет, Twitch!", 10.0, 20.0, 24.0, true, Color::WHITE);
        assert!(w > 50.0);
        let w_clip = dl.draw_text_ellipsis(
            "Очень длинное название трансляции на русском языке",
            10.0,
            60.0,
            120.0,
            24.0,
            false,
            Color::WHITE,
        );
        assert!(w_clip <= 125.0);
    }

    #[test]
    fn rejects_non_finite_geometry_and_non_positive_font_sizes() {
        let mut dl = DrawList::new(Color::BLACK);
        dl.fill_rect(Rect::new(f32::NAN, 0.0, 10.0, 10.0), Color::WHITE);
        dl.rounded_rect(Rect::new(0.0, 0.0, 20.0, 20.0), f32::INFINITY, Color::WHITE);
        assert_eq!(
            dl.draw_text("Hi", 0.0, 0.0, -12.0, false, Color::WHITE),
            0.0
        );
        assert_eq!(
            dl.draw_text_ellipsis("Hi", 0.0, 0.0, -5.0, 16.0, false, Color::WHITE),
            0.0
        );
        assert!(dl.commands.is_empty());
    }
}

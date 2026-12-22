#!/usr/bin/env python3
"""Generates a crisp RGBA icon atlas for RustTwitch using Cairo."""
import math
import cairo

CELL = 64
COLS = 6
ROWS = 3
W = COLS * CELL
H = ROWS * CELL

ICONS = [
    "TwitchLogo",
    "Home",
    "Browse",
    "Search",
    "Following",
    "Settings",
    "Play",
    "Pause",
    "Chat",
    "Quality",
    "Refresh",
    "Back",
    "User",
    "LiveDot",
    "Crown",
    "Shield",
    "Star",
    "Volume",
]


def draw_icon(ctx, name, cx, cy, r):
    ctx.save()
    ctx.translate(cx, cy)
    ctx.set_line_cap(cairo.LINE_CAP_ROUND)
    ctx.set_line_join(cairo.LINE_JOIN_ROUND)
    ctx.set_source_rgba(1.0, 1.0, 1.0, 1.0)

    if name == "TwitchLogo":
        # Crisp pixel-art RustTwitch mascot (identical to webOS launcher icon)
        bubble = [
            "................",
            "................",
            "....DDDDDDDDD...",
            "...DPPPPPPPPPD..",
            "..DPWWWWWWWWPD..",
            "..DPWWWWWWWWPD..",
            "..DPWWWWWWWWPD..",
            "..DPWWWWWWWWPD..",
            "..DPWWWWWWWWPD..",
            "..DPWWWWWWWWPD..",
            "..DPWWWWWWWPD...",
            "..DPPPWPPPPD....",
            "..DDDPPDDDD.....",
            "....DPD.........",
            "....DD..........",
            "................",
        ]
        face_rects = [
            (15.0, 19.0, 17.3333, 21.0, (51, 16, 84)),
            (17.3333, 17.0, 19.6667, 19.0, (51, 16, 84)),
            (19.6667, 19.0, 22.0, 21.0, (51, 16, 84)),
            (26.0, 19.0, 28.3333, 21.0, (51, 16, 84)),
            (28.3333, 17.0, 30.6667, 19.0, (51, 16, 84)),
            (30.6667, 19.0, 33.0, 21.0, (51, 16, 84)),
            (14.0, 23.0, 18.0, 25.0, (255, 124, 164)),
            (30.0, 23.0, 34.0, 25.0, (255, 124, 164)),
            (21.0, 24.0, 22.0, 26.0, (51, 16, 84)),
            (23.5, 25.0, 24.5, 26.0, (51, 16, 84)),
            (26.0, 24.0, 27.0, 26.0, (51, 16, 84)),
            (22.0, 26.0, 26.0, 27.0, (51, 16, 84)),
        ]
        ctx.set_antialias(cairo.ANTIALIAS_NONE)
        size = 64.0
        ox = -32.0
        oy = -32.0
        cell = size / 16.0
        u = size / 48.0
        for gy, row in enumerate(bubble):
            for gx, ch in enumerate(row):
                if ch == "D":
                    ctx.set_source_rgba(51 / 255.0, 16 / 255.0, 84 / 255.0, 1.0)
                elif ch == "P":
                    ctx.set_source_rgba(144 / 255.0, 71 / 255.0, 253 / 255.0, 1.0)
                elif ch == "W":
                    ctx.set_source_rgba(1.0, 1.0, 1.0, 1.0)
                else:
                    continue
                ctx.rectangle(ox + gx * cell, oy + gy * cell, cell, cell)
                ctx.fill()
        for x0, y0, x1, y1, (cr, cg, cb) in face_rects:
            ctx.set_source_rgba(cr / 255.0, cg / 255.0, cb / 255.0, 1.0)
            ctx.rectangle(
                ox + round(x0 * u),
                oy + round(y0 * u),
                max(1.0, round(x1 * u) - round(x0 * u)),
                max(1.0, round(y1 * u) - round(y0 * u)),
            )
            ctx.fill()
    elif name == "Home":
        ctx.move_to(0, -r * 0.75)
        ctx.line_to(r * 0.78, -r * 0.05)
        ctx.line_to(r * 0.58, -r * 0.05)
        ctx.line_to(r * 0.58, r * 0.72)
        ctx.line_to(r * 0.18, r * 0.72)
        ctx.line_to(r * 0.18, r * 0.22)
        ctx.line_to(-r * 0.18, r * 0.22)
        ctx.line_to(-r * 0.18, r * 0.72)
        ctx.line_to(-r * 0.58, r * 0.72)
        ctx.line_to(-r * 0.58, -r * 0.05)
        ctx.line_to(-r * 0.78, -r * 0.05)
        ctx.close_path()
        ctx.fill()
    elif name == "Browse":
        s = r * 0.56
        g = r * 0.14
        for dx in (-s - g * 0.5, g * 0.5):
            for dy in (-s - g * 0.5, g * 0.5):
                ctx.rectangle(dx, dy, s, s)
        ctx.fill()
    elif name == "Search":
        ctx.set_line_width(r * 0.22)
        ctx.arc(-r * 0.16, -r * 0.16, r * 0.46, 0, math.tau)
        ctx.stroke()
        ctx.move_to(r * 0.18, r * 0.18)
        ctx.line_to(r * 0.68, r * 0.68)
        ctx.stroke()
    elif name == "Following":
        ctx.move_to(0, r * 0.72)
        ctx.curve_to(-r * 0.95, r * 0.10, -r * 0.85, -r * 0.75, -r * 0.35, -r * 0.68)
        ctx.curve_to(-r * 0.10, -r * 0.65, 0, -r * 0.38, 0, -r * 0.38)
        ctx.curve_to(0, -r * 0.38, r * 0.10, -r * 0.65, r * 0.35, -r * 0.68)
        ctx.curve_to(r * 0.85, -r * 0.75, r * 0.95, r * 0.10, 0, r * 0.72)
        ctx.close_path()
        ctx.fill()
    elif name == "Settings":
        ctx.set_line_width(r * 0.20)
        ctx.arc(0, 0, r * 0.34, 0, math.tau)
        ctx.stroke()
        for i in range(8):
            ang = i * math.tau / 8.0
            ctx.move_to(math.cos(ang) * r * 0.48, math.sin(ang) * r * 0.48)
            ctx.line_to(math.cos(ang) * r * 0.74, math.sin(ang) * r * 0.74)
            ctx.stroke()
    elif name == "Play":
        ctx.move_to(-r * 0.42, -r * 0.65)
        ctx.line_to(r * 0.66, 0)
        ctx.line_to(-r * 0.42, r * 0.65)
        ctx.close_path()
        ctx.fill()
    elif name == "Pause":
        ctx.rectangle(-r * 0.50, -r * 0.62, r * 0.34, r * 1.24)
        ctx.rectangle(r * 0.16, -r * 0.62, r * 0.34, r * 1.24)
        ctx.fill()
    elif name == "Chat":
        ctx.move_to(-r * 0.72, -r * 0.60)
        ctx.line_to(r * 0.72, -r * 0.60)
        ctx.line_to(r * 0.72, r * 0.38)
        ctx.line_to(-r * 0.12, r * 0.38)
        ctx.line_to(-r * 0.56, r * 0.76)
        ctx.line_to(-r * 0.48, r * 0.38)
        ctx.line_to(-r * 0.72, r * 0.38)
        ctx.close_path()
        ctx.fill()
    elif name == "Quality":
        ctx.set_line_width(r * 0.16)
        for y, knob_x in [(-r * 0.45, -r * 0.20), (0, r * 0.30), (r * 0.45, -r * 0.35)]:
            ctx.move_to(-r * 0.70, y)
            ctx.line_to(r * 0.70, y)
            ctx.stroke()
            ctx.arc(knob_x, y, r * 0.18, 0, math.tau)
            ctx.fill()
    elif name == "Refresh":
        ctx.set_line_width(r * 0.20)
        ctx.arc(0, 0, r * 0.54, 0.4, math.tau - 0.6)
        ctx.stroke()
        ctx.move_to(r * 0.46, -r * 0.60)
        ctx.line_to(r * 0.62, -r * 0.18)
        ctx.line_to(r * 0.20, -r * 0.26)
        ctx.close_path()
        ctx.fill()
    elif name == "Back":
        ctx.set_line_width(r * 0.22)
        ctx.move_to(r * 0.55, 0)
        ctx.line_to(-r * 0.52, 0)
        ctx.stroke()
        ctx.move_to(-r * 0.08, -r * 0.52)
        ctx.line_to(-r * 0.58, 0)
        ctx.line_to(-r * 0.08, r * 0.52)
        ctx.stroke()
    elif name == "User":
        ctx.arc(0, -r * 0.28, r * 0.32, 0, math.tau)
        ctx.fill()
        ctx.arc(0, r * 0.78, r * 0.58, math.pi * 1.12, math.pi * 1.88)
        ctx.fill()
    elif name == "LiveDot":
        ctx.set_source_rgba(0.922, 0.016, 0.0, 1.0)
        ctx.arc(0, 0, r * 0.45, 0, math.tau)
        ctx.fill()
    elif name == "Crown":
        ctx.move_to(-r * 0.72, r * 0.48)
        ctx.line_to(-r * 0.72, -r * 0.36)
        ctx.line_to(-r * 0.26, r * 0.06)
        ctx.line_to(0, -r * 0.52)
        ctx.line_to(r * 0.26, r * 0.06)
        ctx.line_to(r * 0.72, -r * 0.36)
        ctx.line_to(r * 0.72, r * 0.48)
        ctx.close_path()
        ctx.fill()
    elif name == "Shield":
        ctx.move_to(0, -r * 0.74)
        ctx.line_to(r * 0.64, -r * 0.42)
        ctx.line_to(r * 0.52, r * 0.26)
        ctx.line_to(0, r * 0.74)
        ctx.line_to(-r * 0.52, r * 0.26)
        ctx.line_to(-r * 0.64, -r * 0.42)
        ctx.close_path()
        ctx.fill()
    elif name == "Star":
        for i in range(10):
            ang = -math.pi / 2 + i * math.pi / 5
            rad = r * 0.74 if i % 2 == 0 else r * 0.34
            x, y = math.cos(ang) * rad, math.sin(ang) * rad
            if i == 0:
                ctx.move_to(x, y)
            else:
                ctx.line_to(x, y)
        ctx.close_path()
        ctx.fill()
    elif name == "Volume":
        ctx.move_to(-r * 0.68, -r * 0.24)
        ctx.line_to(-r * 0.26, -r * 0.24)
        ctx.line_to(r * 0.20, -r * 0.64)
        ctx.line_to(r * 0.20, r * 0.64)
        ctx.line_to(-r * 0.26, r * 0.24)
        ctx.line_to(-r * 0.68, r * 0.24)
        ctx.close_path()
        ctx.fill()
        ctx.set_line_width(r * 0.16)
        ctx.arc(r * 0.24, 0, r * 0.40, -0.7, 0.7)
        ctx.stroke()

    ctx.restore()


def main():
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, W, H)
    ctx = cairo.Context(surf)
    ctx.set_operator(cairo.OPERATOR_SOURCE)
    ctx.set_source_rgba(0, 0, 0, 0)
    ctx.paint()
    ctx.set_operator(cairo.OPERATOR_OVER)

    for idx, name in enumerate(ICONS):
        col = idx % COLS
        row = idx // COLS
        cx = col * CELL + CELL * 0.5
        cy = row * CELL + CELL * 0.5
        draw_icon(ctx, name, cx, cy, CELL * 0.38)

    surf.flush()
    raw = bytes(surf.get_data())
    # Cairo ARGB32 on little-endian is BGRA premultiplied -> unpremultiply RGBA
    rgba = bytearray(W * H * 4)
    for i in range(0, len(raw), 4):
        b, g, r, a = raw[i], raw[i + 1], raw[i + 2], raw[i + 3]
        if a > 0 and a < 255:
            r = min(255, int(r * 255 / a))
            g = min(255, int(g * 255 / a))
            b = min(255, int(b * 255 / a))
        rgba[i : i + 4] = bytes((r, g, b, a))

    # Simple RLE: [count (1..255), r, g, b, a]
    rle = bytearray()
    i = 0
    total = len(rgba)
    while i < total:
        px = rgba[i : i + 4]
        run = 1
        while i + run * 4 < total and run < 255 and rgba[i + run * 4 : i + (run + 1) * 4] == px:
            run += 1
        rle.append(run)
        rle.extend(px)
        i += run * 4

    out_path = "crates/rusttwitch-ui/src/icon_atlas.rs"
    with open(out_path, "w", encoding="utf-8") as f:
        f.write("//! Generated by scripts/gen_icon_atlas.py — do not edit by hand.\n\n")
        f.write(f"pub const ICON_ATLAS_W: u32 = {W};\n")
        f.write(f"pub const ICON_ATLAS_H: u32 = {H};\n")
        f.write(f"pub const ICON_CELL: u32 = {CELL};\n\n")
        f.write("#[derive(Debug, Clone, Copy, PartialEq, Eq)]\n")
        f.write("#[repr(usize)]\n")
        f.write("pub enum IconKind {\n")
        for name in ICONS:
            f.write(f"    {name},\n")
        f.write("}\n\n")
        f.write("pub fn icon_uv(kind: IconKind) -> (f32, f32, f32, f32) {\n")
        f.write("    let idx = kind as usize;\n")
        f.write(f"    let col = (idx % {COLS}) as f32;\n")
        f.write(f"    let row = (idx / {COLS}) as f32;\n")
        f.write(f"    let cw = {CELL}.0 / {W}.0;\n")
        f.write(f"    let ch = {CELL}.0 / {H}.0;\n")
        f.write("    (col * cw, row * ch, (col + 1.0) * cw, (row + 1.0) * ch)\n")
        f.write("}\n\n")
        f.write("pub fn decode_icon_atlas() -> Vec<u8> {\n")
        f.write(f"    let mut out = Vec::with_capacity({W * H * 4});\n")
        f.write("    let mut i = 0;\n")
        f.write("    while i + 5 <= ICON_ATLAS_RLE.len() {\n")
        f.write("        let count = ICON_ATLAS_RLE[i] as usize;\n")
        f.write("        let px = &ICON_ATLAS_RLE[i + 1..i + 5];\n")
        f.write("        for _ in 0..count {\n")
        f.write("            out.extend_from_slice(px);\n")
        f.write("        }\n")
        f.write("        i += 5;\n")
        f.write("    }\n")
        f.write("    out\n")
        f.write("}\n\n")
        f.write(f"static ICON_ATLAS_RLE: &[u8] = &[\n")
        for j in range(0, len(rle), 20):
            chunk = ", ".join(str(b) for b in rle[j : j + 20])
            f.write(f"    {chunk},\n")
        f.write("];\n")
    print(f"Generated {out_path} ({len(rle)} RLE bytes for {len(ICONS)} icons)")


if __name__ == "__main__":
    main()

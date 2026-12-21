#!/usr/bin/env python3
"""Pure-Pillow Twitch TV icon atlas generator (512x320 GL_RGBA, 47 icons, zero pycairo dep)."""

from __future__ import annotations

import argparse
import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OUT = REPO_ROOT / "crates" / "twitch-render" / "src" / "icon_atlas.rs"

ATLAS_W = 512
ATLAS_H = 320
CELL = 48
SCALE = 4
GRID_COLS = 9
PAD_X = 8
PAD_Y = 4
STEP_X = 56
STEP_Y = 52

WHITE = (255, 255, 255, 255)
CLEAR = (0, 0, 0, 0)
PURPLE = (145, 70, 255, 255)  # #9146FF
LIVE_RED = (235, 4, 0, 255)  # #EB0400

ICONS = [
    "Home",
    "Following",
    "Browse",
    "Search",
    "Settings",
    "Play",
    "Pause",
    "Stop",
    "Volume",
    "Mute",
    "Subtitles",
    "Quality",
    "Chat",
    "Send",
    "Emote",
    "Star",
    "Shield",
    "Crown",
    "User",
    "Bell",
    "Clock",
    "Clip",
    "Poll",
    "Prediction",
    "Trophy",
    "Raid",
    "Refresh",
    "Warning",
    "Check",
    "Close",
    "ChevronLeft",
    "ChevronRight",
    "ChevronUp",
    "ChevronDown",
    "Lock",
    "Qr",
    "Globe",
    "Export",
    "Import",
    "Paint",
    "Eye",
    "EyeOff",
    "Trash",
    "Reply",
    "Pin",
    "TwitchLogo",
    "LiveDot",
]

FULL_COLOR_ICONS = {"TwitchLogo", "LiveDot"}


def s(v: float) -> float:
    return v * SCALE


def draw_icon(name: str) -> Image.Image:
    size = CELL * SCALE
    img = Image.new("RGBA", (size, size), CLEAR)
    d = ImageDraw.Draw(img)
    lw = int(s(3.2))
    thin = int(s(2.4))

    def poly(pts, fill=WHITE, outline=None, width=0):
        d.polygon([(s(x), s(y)) for x, y in pts], fill=fill, outline=outline, width=width)

    def line(pts, fill=WHITE, width=lw):
        d.line([(s(x), s(y)) for x, y in pts], fill=fill, width=width, joint="curve")

    def rect(x0, y0, x1, y1, r=0, fill=None, outline=None, width=0):
        box = [s(x0), s(y0), s(x1), s(y1)]
        if r > 0:
            d.rounded_rectangle(box, radius=s(r), fill=fill, outline=outline, width=width)
        else:
            d.rectangle(box, fill=fill, outline=outline, width=width)

    def ellipse(x0, y0, x1, y1, fill=None, outline=None, width=0):
        d.ellipse([s(x0), s(y0), s(x1), s(y1)], fill=fill, outline=outline, width=width)

    if name == "Home":
        poly([(8, 22), (24, 8), (40, 22), (37, 22), (37, 39), (28, 39), (28, 29), (20, 29), (20, 39), (11, 39), (11, 22)])
    elif name == "Following":
        # Heart
        ellipse(9, 11, 25, 27, fill=WHITE)
        ellipse(23, 11, 39, 27, fill=WHITE)
        poly([(10.5, 22), (24, 38), (37.5, 22)])
    elif name == "Browse":
        for gx, gy in [(9, 9), (26, 9), (9, 26), (26, 26)]:
            rect(gx, gy, gx + 13, gy + 13, r=3, fill=WHITE)
    elif name == "Search":
        ellipse(9, 9, 31, 31, outline=WHITE, width=lw)
        line([(28, 28), (39, 39)], width=int(s(4)))
    elif name == "Settings":
        cx, cy = 24, 24
        for i in range(8):
            ang = i * math.pi / 4.0
            px = cx + math.cos(ang) * 14.5
            py = cy + math.sin(ang) * 14.5
            ellipse(px - 3.6, py - 3.6, px + 3.6, py + 3.6, fill=WHITE)
        ellipse(11, 11, 37, 37, fill=WHITE)
        ellipse(18.5, 18.5, 29.5, 29.5, fill=CLEAR)
    elif name == "Play":
        poly([(15, 10), (37, 24), (15, 38)])
    elif name == "Pause":
        rect(13, 10, 21, 38, r=2, fill=WHITE)
        rect(27, 10, 35, 38, r=2, fill=WHITE)
    elif name == "Stop":
        rect(12, 12, 36, 36, r=3, fill=WHITE)
    elif name == "Volume":
        poly([(8, 18), (16, 18), (25, 10), (25, 38), (16, 30), (8, 30)])
        d.arc([s(21), s(15), s(33), s(33)], -55, 55, fill=WHITE, width=lw)
        d.arc([s(21), s(9), s(40), s(39)], -55, 55, fill=WHITE, width=lw)
    elif name == "Mute":
        poly([(8, 18), (16, 18), (25, 10), (25, 38), (16, 30), (8, 30)])
        line([(30, 18), (40, 30)], width=lw)
        line([(40, 18), (30, 30)], width=lw)
    elif name == "Subtitles":
        rect(6, 11, 42, 37, r=4, outline=WHITE, width=lw)
        line([(12, 22), (20, 22)], width=lw)
        line([(24, 22), (36, 22)], width=lw)
        line([(12, 29), (26, 29)], width=lw)
        line([(30, 29), (36, 29)], width=lw)
    elif name == "Quality":
        line([(9, 14), (39, 14)], width=lw)
        ellipse(15, 9.5, 24, 18.5, fill=WHITE)
        line([(9, 24), (39, 24)], width=lw)
        ellipse(27, 19.5, 36, 28.5, fill=WHITE)
        line([(9, 34), (39, 34)], width=lw)
        ellipse(12, 29.5, 21, 38.5, fill=WHITE)
    elif name == "Chat":
        rect(8, 10, 40, 32, r=5, fill=WHITE)
        poly([(16, 31), (14, 40), (25, 31)])
        rect(14, 17, 34, 20, r=1, fill=CLEAR)
        rect(14, 23, 27, 26, r=1, fill=CLEAR)
    elif name == "Send":
        poly([(8, 10), (41, 24), (8, 38), (13, 24)])
        line([(13, 24), (27, 24)], fill=CLEAR, width=thin)
    elif name == "Emote":
        ellipse(8, 8, 40, 40, outline=WHITE, width=lw)
        ellipse(16, 17, 21, 22, fill=WHITE)
        ellipse(27, 17, 32, 22, fill=WHITE)
        d.arc([s(15), s(16), s(33), s(33)], 20, 160, fill=WHITE, width=lw)
    elif name == "Star":
        pts = []
        for i in range(10):
            r = 16.5 if i % 2 == 0 else 7.2
            ang = -math.pi / 2 + i * math.pi / 5
            pts.append((24 + r * math.cos(ang), 24.5 + r * math.sin(ang)))
        poly(pts)
    elif name == "Shield":
        poly([(24, 7), (39, 13), (38, 25), (32, 35), (24, 41), (16, 35), (10, 25), (9, 13)])
        line([(17, 24), (22, 29), (32, 18)], fill=CLEAR, width=int(s(3.6)))
    elif name == "Crown":
        poly([(8, 34), (9, 16), (17, 24), (24, 12), (31, 24), (39, 16), (40, 34)])
        rect(8, 36, 40, 39, r=1, fill=WHITE)
    elif name == "User":
        ellipse(17, 9, 31, 23, fill=WHITE)
        d.pieslice([s(9), s(26), s(39), s(50)], 180, 360, fill=WHITE)
    elif name == "Bell":
        d.pieslice([s(12), s(10), s(36), s(36)], 180, 360, fill=WHITE)
        rect(12, 22, 36, 33, fill=WHITE)
        rect(8, 31, 40, 35, r=2, fill=WHITE)
        ellipse(20, 35, 28, 41, fill=WHITE)
        ellipse(22, 7, 26, 11, fill=WHITE)
    elif name == "Clock":
        ellipse(8, 8, 40, 40, outline=WHITE, width=lw)
        line([(24, 15), (24, 24), (32, 28)], width=lw)
    elif name == "Clip":
        # Clapperboard
        rect(9, 18, 39, 38, r=3, fill=WHITE)
        poly([(9, 17), (38, 10), (39.5, 16), (10.5, 23)])
        line([(15, 15), (18, 21)], fill=CLEAR, width=thin)
        line([(25, 12.5), (28, 18.5)], fill=CLEAR, width=thin)
        poly([(20, 23), (30, 28), (20, 33)], fill=CLEAR)
    elif name == "Poll":
        rect(9, 25, 17, 38, r=2, fill=WHITE)
        rect(20, 12, 28, 38, r=2, fill=WHITE)
        rect(31, 19, 39, 38, r=2, fill=WHITE)
    elif name == "Prediction":
        # Crystal ball / trend diamond
        poly([(24, 8), (38, 22), (24, 34), (10, 22)])
        rect(15, 36, 33, 40, r=2, fill=WHITE)
    elif name == "Trophy":
        rect(14, 10, 34, 24, r=3, fill=WHITE)
        ellipse(14, 16, 34, 30, fill=WHITE)
        d.arc([s(8), s(12), s(19), s(24)], 90, 270, fill=WHITE, width=thin)
        d.arc([s(29), s(12), s(40), s(24)], -90, 90, fill=WHITE, width=thin)
        rect(21, 28, 27, 35, fill=WHITE)
        rect(15, 34, 33, 39, r=2, fill=WHITE)
    elif name == "Raid":
        # Group arrows / portal
        line([(9, 17), (33, 17)], width=lw)
        poly([(29, 10), (39, 17), (29, 24)])
        line([(39, 31), (15, 31)], width=lw)
        poly([(19, 24), (9, 31), (19, 38)])
    elif name == "Refresh":
        d.arc([s(10), s(10), s(38), s(38)], 35, 315, fill=WHITE, width=lw)
        poly([(29, 8), (39, 11), (34, 20)])
    elif name == "Warning":
        poly([(24, 8), (41, 38), (7, 38)])
        rect(22, 18, 26, 28, r=1, fill=CLEAR)
        ellipse(22, 31, 26, 35, fill=CLEAR)
    elif name == "Check":
        line([(10, 25), (20, 35), (38, 14)], width=int(s(4.2)))
    elif name == "Close":
        line([(13, 13), (35, 35)], width=int(s(4.0)))
        line([(35, 13), (13, 35)], width=int(s(4.0)))
    elif name == "ChevronLeft":
        line([(29, 11), (16, 24), (29, 37)], width=int(s(4.0)))
    elif name == "ChevronRight":
        line([(19, 11), (32, 24), (19, 37)], width=int(s(4.0)))
    elif name == "ChevronUp":
        line([(11, 29), (24, 16), (37, 29)], width=int(s(4.0)))
    elif name == "ChevronDown":
        line([(11, 19), (24, 32), (37, 19)], width=int(s(4.0)))
    elif name == "Lock":
        d.arc([s(15), s(9), s(33), s(27)], 180, 360, fill=WHITE, width=lw)
        rect(11, 20, 37, 39, r=4, fill=WHITE)
        ellipse(21.5, 27, 26.5, 32, fill=CLEAR)
    elif name == "Qr":
        rect(9, 9, 21, 21, r=1, outline=WHITE, width=thin)
        rect(13, 13, 17, 17, fill=WHITE)
        rect(27, 9, 39, 21, r=1, outline=WHITE, width=thin)
        rect(31, 13, 35, 17, fill=WHITE)
        rect(9, 27, 21, 39, r=1, outline=WHITE, width=thin)
        rect(13, 31, 17, 35, fill=WHITE)
        rect(27, 27, 32, 32, fill=WHITE)
        rect(34, 34, 39, 39, fill=WHITE)
        rect(34, 27, 39, 31, fill=WHITE)
        rect(27, 34, 31, 39, fill=WHITE)
    elif name == "Globe":
        ellipse(9, 9, 39, 39, outline=WHITE, width=thin)
        ellipse(17, 9, 31, 39, outline=WHITE, width=thin)
        line([(9, 24), (39, 24)], width=thin)
        line([(12, 16), (36, 16)], width=thin)
        line([(12, 32), (36, 32)], width=thin)
    elif name == "Export":
        line([(24, 28), (24, 10)], width=lw)
        poly([(16, 17), (24, 8), (32, 17)])
        line([(10, 29), (10, 38), (38, 38), (38, 29)], width=lw)
    elif name == "Import":
        line([(24, 9), (24, 28)], width=lw)
        poly([(16, 21), (24, 30), (32, 21)])
        line([(10, 29), (10, 38), (38, 38), (38, 29)], width=lw)
    elif name == "Paint":
        # Brush / palette
        ellipse(9, 10, 39, 38, fill=WHITE)
        ellipse(25, 25, 36, 36, fill=CLEAR)
        for cx, cy in [(17, 19), (24, 15), (31, 19), (16, 28)]:
            ellipse(cx - 2.6, cy - 2.6, cx + 2.6, cy + 2.6, fill=CLEAR)
    elif name == "Eye":
        d.arc([s(6), s(12), s(42), s(38)], 190, 350, fill=WHITE, width=lw)
        d.arc([s(6), s(10), s(42), s(36)], 10, 170, fill=WHITE, width=lw)
        ellipse(18, 18, 30, 30, fill=WHITE)
        ellipse(21.5, 21.5, 26.5, 26.5, fill=CLEAR)
    elif name == "EyeOff":
        d.arc([s(6), s(12), s(42), s(38)], 190, 350, fill=WHITE, width=lw)
        d.arc([s(6), s(10), s(42), s(36)], 10, 170, fill=WHITE, width=lw)
        ellipse(19, 19, 29, 29, fill=WHITE)
        line([(10, 10), (38, 38)], width=int(s(3.8)))
    elif name == "Trash":
        line([(11, 14), (37, 14)], width=lw)
        rect(19, 9, 29, 14, r=1, outline=WHITE, width=thin)
        poly([(13, 16), (35, 16), (33, 39), (15, 39)])
        line([(20, 21), (20, 34)], fill=CLEAR, width=thin)
        line([(28, 21), (28, 34)], fill=CLEAR, width=thin)
    elif name == "Reply":
        poly([(20, 12), (8, 23), (20, 34), (20, 27), (31, 27), (38, 36), (38, 25), (32, 19), (20, 19)])
    elif name == "Pin":
        rect(16, 9, 32, 14, r=2, fill=WHITE)
        poly([(18, 14), (30, 14), (32, 24), (36, 27), (12, 27), (16, 24)])
        line([(24, 27), (24, 40)], width=lw)
    elif name == "TwitchLogo":
        # Stylized Twitch speech-bubble glitch mark
        poly([(12, 7), (40, 7), (40, 28), (30, 38), (23, 38), (17, 43), (17, 38), (9, 38), (9, 13)], fill=PURPLE)
        poly([(14, 11), (36, 11), (36, 26), (29, 33), (21, 33), (17, 37), (17, 33), (14, 33)], fill=WHITE)
        rect(22, 16, 25.5, 25, r=0.5, fill=PURPLE)
        rect(29, 16, 32.5, 25, r=0.5, fill=PURPLE)
    elif name == "LiveDot":
        ellipse(11, 11, 37, 37, fill=LIVE_RED)
        ellipse(17, 17, 31, 31, fill=(255, 110, 100, 180))
    else:
        raise ValueError(f"Unknown icon: {name}")

    return img.resize((CELL, CELL), Image.Resampling.LANCZOS)


def build_atlas() -> tuple[list[tuple[str, int, int, int, int, bool]], bytes]:
    atlas = Image.new("RGBA", (ATLAS_W, ATLAS_H), CLEAR)
    entries: list[tuple[str, int, int, int, int, bool]] = []
    for idx, name in enumerate(ICONS):
        col = idx % GRID_COLS
        row = idx // GRID_COLS
        x = PAD_X + col * STEP_X
        y = PAD_Y + row * STEP_Y
        assert x + CELL <= ATLAS_W and y + CELL <= ATLAS_H, f"Icon {name} out of bounds: ({x}, {y})"
        icon_img = draw_icon(name)
        atlas.paste(icon_img, (x, y))
        entries.append((name, x, y, CELL, CELL, name in FULL_COLOR_ICONS))

    rgba = atlas.tobytes()
    assert len(rgba) == ATLAS_W * ATLAS_H * 4
    rle = bytearray()
    i, n = 0, len(rgba)
    while i < n:
        px = rgba[i : i + 4]
        run = 1
        while i + run * 4 < n and rgba[i + run * 4 : i + run * 4 + 4] == px and run < 255:
            run += 1
        rle.append(run)
        rle.extend(px)
        i += run * 4
    return entries, bytes(rle)


def generate_rust(entries: list[tuple[str, int, int, int, int, bool]], rle: bytes) -> str:
    lines = [
        "//! Generated by `scripts/gen_icon_atlas.py` (pure Pillow, 512x320 GL_RGBA, 47 Twitch icons).",
        "",
        f"pub const ICON_ATLAS_WIDTH: u32 = {ATLAS_W};",
        f"pub const ICON_ATLAS_HEIGHT: u32 = {ATLAS_H};",
        f"pub const ICON_ATLAS_RGBA_BYTES: usize = {(ATLAS_W * ATLAS_H * 4)};",
        "",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]",
        "pub enum IconKind {",
    ]
    for name, *_ in entries:
        lines.append(f"    {name},")
    lines.extend(
        [
            "}",
            "",
            "impl IconKind {",
            "    pub const ALL: &'static [IconKind] = &[",
        ]
    )
    for name, *_ in entries:
        lines.append(f"        IconKind::{name},")
    lines.extend(
        [
            "    ];",
            "}",
            "",
            "#[derive(Debug, Clone, Copy, PartialEq, Eq)]",
            "pub struct IconRect {",
            "    pub x: u16,",
            "    pub y: u16,",
            "    pub w: u16,",
            "    pub h: u16,",
            "    pub full_color: bool,",
            "}",
            "",
            "pub fn icon_rect(kind: IconKind) -> IconRect {",
            "    match kind {",
        ]
    )
    for name, ix, iy, iw, ih, fc in entries:
        fc_s = "true" if fc else "false"
        lines.extend(
            [
                f"        IconKind::{name} => IconRect {{",
                f"            x: {ix},",
                f"            y: {iy},",
                f"            w: {iw},",
                f"            h: {ih},",
                f"            full_color: {fc_s},",
                "        },",
            ]
        )
    lines.extend(
        [
            "    }",
            "}",
            "",
            "pub fn decode_icon_atlas_rgba() -> Vec<u8> {",
            "    let mut out = Vec::with_capacity(ICON_ATLAS_RGBA_BYTES);",
            "    let mut i = 0;",
            "    while i + 4 < ICON_ATLAS_RLE.len() {",
            "        let count = ICON_ATLAS_RLE[i] as usize;",
            "        let px = [",
            "            ICON_ATLAS_RLE[i + 1],",
            "            ICON_ATLAS_RLE[i + 2],",
            "            ICON_ATLAS_RLE[i + 3],",
            "            ICON_ATLAS_RLE[i + 4],",
            "        ];",
            "        for _ in 0..count {",
            "            out.extend_from_slice(&px);",
            "        }",
            "        i += 5;",
            "    }",
            "    out",
            "}",
            "",
            "#[rustfmt::skip]",
            "static ICON_ATLAS_RLE: &[u8] = &[",
        ]
    )
    for idx in range(0, len(rle), 25):
        chunk = ", ".join(str(b) for b in rle[idx : idx + 25])
        lines.append(f"    {chunk},")
    lines.append("];")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Generate pure-Pillow RLE-compressed 512x320 GL_RGBA icon atlas for twitch-render."
    )
    parser.add_argument("--out", default=str(DEFAULT_OUT), help="Output Rust module path")
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify output file matches freshly generated atlas without writing",
    )
    args = parser.parse_args()

    entries, rle = build_atlas()
    code = generate_rust(entries, rle)
    out_path = Path(args.out)

    if args.check:
        if not out_path.is_file():
            print(f"FAIL: missing {out_path}", file=sys.stderr)
            return 1
        existing = out_path.read_text(encoding="utf-8")
        if existing != code:
            print(
                f"FAIL: {out_path} is out of date (regenerate with scripts/gen_icon_atlas.py)",
                file=sys.stderr,
            )
            return 1
        print(
            f"OK: {out_path} fresh ({ATLAS_W}x{ATLAS_H}, icons={len(entries)}, rle={len(rle)} B)"
        )
        return 0

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(code, encoding="utf-8")
    print(
        f"Wrote {out_path} ({ATLAS_W}x{ATLAS_H}, icons={len(entries)}, "
        f"rle={len(rle)} B, decoded={ATLAS_W * ATLAS_H * 4} B)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

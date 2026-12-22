#!/usr/bin/env python3
"""Generates ultra-crisp pixel-art webOS 3.5 icons & splash for RustTwitch.

Faithful reproduction of the RustTwitch pixel-art speech-bubble mascot:
  - Dark purple outline / eyes / mouth: #331054
  - Vibrant Twitch purple frame:        #9047FD
  - White face interior:                #FFFFFF
  - Blush cheeks:                       #FF7CA4
  - Bubble geometry: exact 16x16 grid
  - Face geometry:   exact 48-unit symmetric sub-grid (^^ eyes, blush, w mouth)

Outputs:
  - icon_v3.png      (80x80,   transparent RGBA — pairs with iconColor #FFFFFF)
  - largeIcon_v3.png (130x130, transparent RGBA — pairs with iconColor #FFFFFF)
  - splash_v3.png    (1280x720, centered on #0E0E10 dark TV background)
Also writes legacy filenames (icon.png, largeIcon.png, splash.png) for compatibility.
"""
import os
import struct
import sys
import zlib

# Exact 16x16 outer speech-bubble grid extracted from the source icon.
#   . = transparent
#   D = dark purple outline (#331054)
#   P = vibrant Twitch purple frame (#9047FD)
#   W = pure white face interior (#FFFFFF)
BUBBLE_16 = [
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

assert len(BUBBLE_16) == 16 and all(len(r) == 16 for r in BUBBLE_16)

DARK = (51, 16, 84, 255)      # #331054
PURPLE = (144, 71, 253, 255)  # #9047FD
WHITE = (255, 255, 255, 255)  # #FFFFFF
PINK = (255, 124, 164, 255)   # #FF7CA4
TRANSPARENT = (0, 0, 0, 0)
BG_SPLASH = (14, 14, 16, 255)  # #0E0E10

# Face rectangles in normalized 48-unit coordinates (x0, y0, x1, y1, rgba).
# Bubble occupies x=[2..14] -> [6..42], y=[2..15] -> [6..45], horizontal center = 24.0.
FACE_RECTS_48 = [
    # Left `^` eye
    (15.0, 19.0, 17.3333, 21.0, DARK),
    (17.3333, 17.0, 19.6667, 19.0, DARK),
    (19.6667, 19.0, 22.0, 21.0, DARK),
    # Right `^` eye (exact mirror around x=24.0)
    (26.0, 19.0, 28.3333, 21.0, DARK),
    (28.3333, 17.0, 30.6667, 19.0, DARK),
    (30.6667, 19.0, 33.0, 21.0, DARK),
    # Pink blush cheeks
    (14.0, 23.0, 18.0, 25.0, PINK),
    (30.0, 23.0, 34.0, 25.0, PINK),
    # Cute `w` mouth
    (21.0, 24.0, 22.0, 26.0, DARK),
    (23.5, 25.0, 24.5, 26.0, DARK),
    (26.0, 24.0, 27.0, 26.0, DARK),
    (22.0, 26.0, 26.0, 27.0, DARK),
]


def sample_mascot_48(ux, uy):
    """Point-sample the mascot at normalized 48-unit coords (ux, uy) in [0, 48)."""
    if ux < 0.0 or ux >= 48.0 or uy < 0.0 or uy >= 48.0:
        return TRANSPARENT
    # Face details are drawn crisp on top of the white interior.
    for x0, y0, x1, y1, color in FACE_RECTS_48:
        if x0 <= ux < x1 and y0 <= uy < y1:
            return color
    gx = int(ux // 3.0)
    gy = int(uy // 3.0)
    ch = BUBBLE_16[gy][gx]
    if ch == "D":
        return DARK
    if ch == "P":
        return PURPLE
    if ch == "W":
        return WHITE
    return TRANSPARENT


def blend_over(fg, bg):
    fa = fg[3]
    if fa == 255:
        return fg
    if fa == 0:
        return bg
    inv = 255 - fa
    return (
        (fg[0] * fa + bg[0] * inv) // 255,
        (fg[1] * fa + bg[1] * inv) // 255,
        (fg[2] * fa + bg[2] * inv) // 255,
        255,
    )


def write_png(path, w, h, rgba_fn):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            r, g, b, a = rgba_fn(x, y)
            raw.extend((r, g, b, a))

    def chunk(tag, data):
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    ihdr = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def make_icon_sampler(w, h, box, bg=None):
    ox = (w - box) / 2.0
    oy = (h - box) / 2.0

    def sample(x, y):
        # Sample exact pixel center for clean, crisp pixel-art edges without blur.
        ux = ((x + 0.5) - ox) * 48.0 / box
        uy = ((y + 0.5) - oy) * 48.0 / box
        fg = sample_mascot_48(ux, uy)
        if bg is None:
            return fg
        return blend_over(fg, bg)

    return sample


def main():
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "dist/icons"
    os.makedirs(out_dir, exist_ok=True)
    # 80x80: exact 5px per bubble cell (16 * 5 = 80), transparent RGBA
    for name in ("icon_v3.png", "icon.png"):
        write_png(os.path.join(out_dir, name), 80, 80, make_icon_sampler(80, 80, 80.0))
    # 130x130: crisp 8px per bubble cell (16 * 8 = 128), centered transparent RGBA
    for name in ("largeIcon_v3.png", "largeIcon.png"):
        write_png(os.path.join(out_dir, name), 130, 130, make_icon_sampler(130, 130, 128.0))
    # 1280x720: crisp 18px per bubble cell (16 * 18 = 288), centered on flat #0E0E10
    for name in ("splash_v3.png", "splash.png"):
        write_png(
            os.path.join(out_dir, name),
            1280,
            720,
            make_icon_sampler(1280, 720, 288.0, BG_SPLASH),
        )
    print(f"Generated crisp RustTwitch pixel-art webOS icons (v3) in {out_dir}")


if __name__ == "__main__":
    main()

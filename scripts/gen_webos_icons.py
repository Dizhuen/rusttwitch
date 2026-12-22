#!/usr/bin/env python3
"""Generates ultra-crisp flat 20x20 pixel-art webOS 3.5 icons & splash for RustTwitch.

Zero gradients, zero smooth corners, zero shading clutter — pure 3-color flat pixel art
with exact integer pixel scaling:
  - icon_v2.png      (80x80,   4x4 px per sprite cell)
  - largeIcon_v2.png (130x130, 6x6 px per sprite cell, centered on flat #9146FF)
  - splash_v2.png    (1280x720, 12x12 px per sprite cell on flat #0E0E10)
Also writes legacy names (icon.png, largeIcon.png, splash.png) for compatibility.
"""
import os
import struct
import sys
import zlib

# Pure 20x20 flat pixel-art Twitch speech-bubble mascot with crisp `^^` happy eyes.
# Legend:
#   . = background (#9146FF on icon tile, #0E0E10 on splash)
#   O = crisp dark outline & ^^ eyes (#18181B)
#   W = pure flat white (#FFFFFF)
SPRITE_20 = [
    "....................",
    "....................",
    "....OOOOOOOOOOOOOO..",
    "...OOWWWWWWWWWWWWO..",
    "..OOWWWWWWWWWWWWWO..",
    "..OWWWWWWWWWWWWWWO..",
    "..OWWWWWWWWWWWWWWO..",
    "..OWWWOWWWWWOWWWWO..",
    "..OWWOWOWWWOWOWWWO..",
    "..OWWWWWWWWWWWWWWO..",
    "..OWWWWWWWWWWWWWWO..",
    "..OWWWWWWWWWWWWWWO..",
    "..OWWWWWWWWWWWWWWO..",
    "..OWWWWWWWWWWWWWOO..",
    "..OOOOOWWWWWWWWOO...",
    "......OWWWWWWWOO....",
    "......OWWOOOOOO.....",
    "......OOO...........",
    "....................",
    "....................",
]

assert len(SPRITE_20) == 20 and all(len(r) == 20 for r in SPRITE_20)

BG_PURPLE = (145, 70, 255)   # #9146FF
BG_SPLASH = (14, 14, 16)     # #0E0E10
OUTLINE = (24, 24, 27)       # #18181B
WHITE = (255, 255, 255)      # #FFFFFF


def write_png(path, w, h, rgb_fn):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            r, g, b = rgb_fn(x, y)
            raw.extend((r, g, b, 255))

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


def make_sampler(w, h, scale, bg_rgb):
    box = 20 * scale
    ox = (w - box) // 2
    oy = (h - box) // 2

    def sample(x, y):
        if ox <= x < ox + box and oy <= y < oy + box:
            ch = SPRITE_20[(y - oy) // scale][(x - ox) // scale]
            if ch == "O":
                return OUTLINE
            if ch == "W":
                return WHITE
        return bg_rgb

    return sample


def main():
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "dist/icons"
    os.makedirs(out_dir, exist_ok=True)
    # 80x80: exact 4x4 integer pixels
    for name in ("icon_v2.png", "icon.png"):
        write_png(os.path.join(out_dir, name), 80, 80, make_sampler(80, 80, 4, BG_PURPLE))
    # 130x130: exact 6x6 integer pixels centered on flat #9146FF
    for name in ("largeIcon_v2.png", "largeIcon.png"):
        write_png(os.path.join(out_dir, name), 130, 130, make_sampler(130, 130, 6, BG_PURPLE))
    # 1280x720: exact 12x12 integer pixels centered on flat #0E0E10
    for name in ("splash_v2.png", "splash.png"):
        write_png(os.path.join(out_dir, name), 1280, 720, make_sampler(1280, 720, 12, BG_SPLASH))
    print(f"Generated flat 20x20 pixel-art webOS icons in {out_dir}")


if __name__ == "__main__":
    main()

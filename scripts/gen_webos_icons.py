#!/usr/bin/env python3
"""Generates higher-resolution crisp pixel-art webOS 3.5 icons & splash for RustTwitch.

26x26 pixel-art Twitch speech-bubble mascot with cute `^^` happy eyes,
scaled with nearest-neighbor crispness to:
  - icon.png      (80x80)
  - largeIcon.png (130x130)
  - splash.png    (1280x720)
"""
import os
import struct
import sys
import zlib

# 26x26 pixel-art sprite ('.' = background tile)
# Legend:
#   O = dark outline (#1A122B)
#   W = pure white face (#FFFFFF)
#   S = soft lavender inner shading (#DCD0FF)
#   E = happy ^^ eye (#2D1657)
#   B = soft pink pixel blush (#FF9ECA)
#   H = subtle sparkle/highlight (#C9A7FF)
#   D = drop shadow on purple tile (#5E22C8)
SPRITE_26 = [
    "..........................",
    "..........................",
    ".....OOOOOOOOOOOOOOOOO....",
    "....OSSSSSSSSSSSSSSSSOO...",
    "....OSWWWWWWWWWWWWWWWSO...",
    "...OOSWWWWWWWWWWWWWWWSOD..",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWWWEWWWWWWWEWWWWSOD.",
    "...OSWWWEWEWWWWWEWEWWWSOD.",
    "...OSWWEWWWEWWWEWWWEWWSOD.",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWBBWWWWWWWWWBBWWSOD.",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWWWWWWWWWWWWWWWWSOD.",
    "...OSWWWWWWWWWWWWWWWWSOOD.",
    "...OSSSSSWWWWWWWWWWWWSOD..",
    "...OOOOOOSWWWWWWWWWWSOOD..",
    ".......OOSWWWWWWWWWSOOD...",
    ".......OSWWOOOOOOOOOOD....",
    ".......OSWO.DDDDDDDDD.....",
    ".......OOO................",
    "..........................",
    "..........................",
]

assert len(SPRITE_26) == 26 and all(len(r) == 26 for r in SPRITE_26)


def write_png(path, w, h, rgb_fn):
    raw = bytearray()
    for y in range(h):
        raw.append(0)
        for x in range(w):
            r, g, b = rgb_fn(x, y, w, h)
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


def tile_bg(px, py, grid_n, is_splash):
    if is_splash:
        return (11, 12, 16)
    # Crisp pixel-art Twitch purple tile with subtle stepped border bevel
    if px == 0 or py == 0:
        return (169, 112, 255)  # top-left pixel highlight
    if px == grid_n - 1 or py == grid_n - 1:
        return (104, 42, 214)   # bottom-right pixel bevel
    # Subtle vertical purple gradient quantized to pixel grid
    t = py / max(1, grid_n - 1)
    r = int(154 - 22 * t)
    g = int(80 - 20 * t)
    b = int(255 - 12 * t)
    return (r, g, b)


PALETTE = {
    "O": (26, 18, 43),
    "W": (255, 255, 255),
    "S": (220, 208, 255),
    "E": (45, 22, 87),
    "B": (255, 158, 202),
    "H": (201, 167, 255),
    "D": (94, 34, 200),
}


def sample_icon(x, y, w, h):
    # Map icon pixels cleanly onto the 26x26 pixel-art grid
    gx = min(25, (x * 26) // w)
    gy = min(25, (y * 26) // h)
    ch = SPRITE_26[gy][gx]
    if ch == ".":
        return tile_bg(gx, gy, 26, False)
    return PALETTE[ch]


def sample_splash(x, y, w, h):
    # Centered 26x26 mascot at 10px per sprite pixel (260x260) on #0B0C10 dark slate
    scale = 10
    box = 26 * scale
    ox = (w - box) // 2
    oy = (h - box) // 2
    if ox <= x < ox + box and oy <= y < oy + box:
        gx = (x - ox) // scale
        gy = (y - oy) // scale
        ch = SPRITE_26[gy][gx]
        if ch == "D":
            return (22, 18, 34)
        if ch != ".":
            return PALETTE[ch]
    # Subtle radial purple ambient glow behind mascot
    dx = (x - w * 0.5) / 260.0
    dy = (y - h * 0.5) / 260.0
    d2 = dx * dx + dy * dy
    if d2 < 1.0:
        glow = (1.0 - d2) * (1.0 - d2) * 0.16
        return (
            min(255, int(11 + 145 * glow)),
            min(255, int(12 + 70 * glow)),
            min(255, int(16 + 255 * glow)),
        )
    return (11, 12, 16)


def main():
    out_dir = sys.argv[1] if len(sys.argv) > 1 else "dist/icons"
    os.makedirs(out_dir, exist_ok=True)
    write_png(os.path.join(out_dir, "icon.png"), 80, 80, sample_icon)
    write_png(os.path.join(out_dir, "largeIcon.png"), 130, 130, sample_icon)
    write_png(os.path.join(out_dir, "splash.png"), 1280, 720, sample_splash)
    print(f"Generated crisp 26x26 pixel-art webOS icons in {out_dir}")


if __name__ == "__main__":
    main()

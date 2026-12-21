#!/usr/bin/env python3
"""Generate crates/twitch-render/src/font_atlas.rs (1024xH GL_ALPHA, ASCII + Cyrillic + symbols)."""

from __future__ import annotations

import argparse
import glob
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OUT = REPO_ROOT / "crates" / "twitch-render" / "src" / "font_atlas.rs"

CHARS = (
    [chr(c) for c in range(32, 127)]
    + [chr(c) for c in range(0x0410, 0x0450)]
    + [
        "Ё",
        "ё",
        "І",
        "і",
        "Ї",
        "ї",
        "Є",
        "є",
        "Ґ",
        "ґ",
        "Ў",
        "ў",
        "•",
        "—",
        "–",
        "−",
        "…",
        "«",
        "»",
        "‹",
        "›",
        "“",
        "”",
        "„",
        "‘",
        "’",
        "←",
        "→",
        "◄",
        "►",
        "№",
        "✓",
        "×",
        "·",
        "₽",
        "€",
        "°",
    ]
)

ATLAS_W = 1024
MAX_ATLAS_H = 1024
PAD = 2

FONT_CANDIDATES = [
    ("Roboto-Regular.ttf", "Roboto-Bold.ttf"),
    ("LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf"),
    ("DejaVuSans.ttf", "DejaVuSans-Bold.ttf"),
]


def find_font_file(name: str) -> str | None:
    for pattern in (
        f"/usr/share/fonts/**/{name}",
        f"/usr/local/share/fonts/**/{name}",
    ):
        hits = sorted(glob.glob(pattern, recursive=True))
        if hits:
            return hits[0]
    return None


def resolve_font_pair(reg_arg: str | None, bold_arg: str | None) -> tuple[str, str]:
    if reg_arg or bold_arg:
        reg = reg_arg or bold_arg
        bold = bold_arg or reg_arg
        assert reg and bold
        if not Path(reg).is_file():
            raise FileNotFoundError(f"Font not found: {reg}")
        if not Path(bold).is_file():
            raise FileNotFoundError(f"Font not found: {bold}")
        return reg, bold

    for reg_name, bold_name in FONT_CANDIDATES:
        reg = find_font_file(reg_name)
        bold = find_font_file(bold_name)
        if reg and bold:
            return reg, bold

    raise FileNotFoundError(
        "No supported sans-serif font pair found (tried Roboto, LiberationSans, DejaVuSans)"
    )


def has_real_glyph(font: ImageFont.FreeTypeFont, ch: str, notdef_bytes: bytes) -> bool:
    if ch == " ":
        return True
    bb = font.getbbox(ch)
    if bb is None or bb[2] <= bb[0] or bb[3] <= bb[1]:
        return False
    im = Image.new("L", (64, 64), 0)
    ImageDraw.Draw(im).text((8, 8), ch, font=font, fill=255)
    return im.tobytes() != notdef_bytes


def render_notdef(font: ImageFont.FreeTypeFont) -> bytes:
    im = Image.new("L", (64, 64), 0)
    ImageDraw.Draw(im).text((8, 8), "\uffff", font=font, fill=255)
    return im.tobytes()


def pack_atlas(
    reg_path: str, bold_path: str, font_size: int
) -> tuple[int, list[tuple[int, bool, int, int, int, int, int, int, int]], bytes]:
    font_reg = ImageFont.truetype(reg_path, font_size)
    font_bold = ImageFont.truetype(bold_path, font_size)
    notdef_reg = render_notdef(font_reg)
    notdef_bold = render_notdef(font_bold)

    # Per-glyph fallback for symbols like ✓ and ₽ that LiberationSans omits.
    fb_reg_path = find_font_file("DejaVuSans.ttf")
    fb_bold_path = find_font_file("DejaVuSans-Bold.ttf")
    fb_reg = ImageFont.truetype(fb_reg_path, font_size) if fb_reg_path else None
    fb_bold = ImageFont.truetype(fb_bold_path, font_size) if fb_bold_path else None

    items = []
    x, y, row_h = PAD, PAD, 0
    for bold, primary, notdef, fallback in (
        (False, font_reg, notdef_reg, fb_reg),
        (True, font_bold, notdef_bold, fb_bold),
    ):
        for ch in CHARS:
            font = primary
            if fallback is not None and not has_real_glyph(primary, ch, notdef):
                font = fallback
            bbox = font.getbbox(ch)
            adv = font.getlength(ch)
            if bbox is None or bbox[2] <= bbox[0] or bbox[3] <= bbox[1]:
                items.append((ord(ch), bold, None, 0, 0, 0, 0, adv))
                continue
            gw, gh = bbox[2] - bbox[0], bbox[3] - bbox[1]
            img = Image.new("L", (gw + 2, gh + 2), 0)
            ImageDraw.Draw(img).text((1 - bbox[0], 1 - bbox[1]), ch, font=font, fill=255)
            bw, bh = img.size
            if x + bw + PAD > ATLAS_W:
                x = PAD
                y += row_h + PAD
                row_h = 0
            items.append((ord(ch), bold, img, x, y, bbox[0] - 1, bbox[1] - 1, adv))
            x += bw + PAD
            row_h = max(row_h, bh)

    used_h = y + row_h + PAD
    atlas_h = 1
    while atlas_h < used_h:
        atlas_h *= 2
    if atlas_h > MAX_ATLAS_H:
        raise RuntimeError(
            f"Font atlas height {atlas_h} (used {used_h}) exceeds 1024 px VRAM budget at size {font_size}"
        )

    atlas = Image.new("L", (ATLAS_W, atlas_h), 0)
    glyphs: list[tuple[int, bool, int, int, int, int, int, int, int]] = []
    for cp, bold, img, gx, gy, xoff, yoff, adv in items:
        if img is not None:
            atlas.paste(img, (gx, gy))
            gw, gh = img.size
        else:
            gw, gh = 0, 0
        glyphs.append((cp, bold, gx, gy, gw, gh, xoff, yoff, int(round(adv * 16))))

    glyphs.sort(key=lambda g: (g[1], g[0]))
    raw = atlas.tobytes()
    rle = bytearray()
    i, n = 0, len(raw)
    while i < n:
        val = raw[i]
        run = 1
        while i + run < n and raw[i + run] == val and run < 255:
            run += 1
        rle.append(run)
        rle.append(val)
        i += run

    return atlas_h, glyphs, bytes(rle)


def generate_rust(
    atlas_h: int,
    font_size: int,
    glyphs: list[tuple[int, bool, int, int, int, int, int, int, int]],
    rle: bytes,
    reg_name: str,
    bold_name: str,
) -> str:
    lines = [
        f"//! Generated by `scripts/gen_font_atlas.py` ({reg_name} / {bold_name}, {font_size} px).",
        "//! Covers ASCII 32..127, Cyrillic U+0410..U+044F, ЁёІіЇїЄєҐґЎў, and UI symbols.",
        "",
        f"pub const FONT_ATLAS_WIDTH: u32 = {ATLAS_W};",
        f"pub const FONT_ATLAS_HEIGHT: u32 = {atlas_h};",
        f"pub const BAKED_FONT_SIZE: f32 = {font_size}.0;",
        "",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq)]",
        "pub struct GlyphInfo {",
        "    pub cp: u32,",
        "    pub bold: bool,",
        "    pub x: u16,",
        "    pub y: u16,",
        "    pub w: u16,",
        "    pub h: u16,",
        "    pub xoff: i16,",
        "    pub yoff: i16,",
        "    pub adv_16: u16,",
        "}",
        "",
        "pub const GLYPHS: &[GlyphInfo] = &[",
    ]
    for cp, bold, gx, gy, gw, gh, xoff, yoff, adv16 in glyphs:
        b = "true" if bold else "false"
        lines.extend(
            [
                "    GlyphInfo {",
                f"        cp: {cp},",
                f"        bold: {b},",
                f"        x: {gx},",
                f"        y: {gy},",
                f"        w: {gw},",
                f"        h: {gh},",
                f"        xoff: {xoff},",
                f"        yoff: {yoff},",
                f"        adv_16: {adv16},",
                "    },",
            ]
        )
    lines.extend(
        [
            "];",
            "",
            "pub fn find_glyph(ch: char, bold: bool) -> Option<&'static GlyphInfo> {",
            "    let cp = ch as u32;",
            "    GLYPHS",
            "        .binary_search_by_key(&(bold, cp), |g| (g.bold, g.cp))",
            "        .ok()",
            "        .or_else(|| {",
            "            GLYPHS",
            "                .binary_search_by_key(&(!bold, cp), |g| (g.bold, g.cp))",
            "                .ok()",
            "        })",
            "        .map(|i| &GLYPHS[i])",
            "}",
            "",
            "pub fn measure_text(text: &str, size: f32, bold: bool) -> f32 {",
            "    let scale = size / BAKED_FONT_SIZE;",
            "    text.chars()",
            "        .map(|c| {",
            "            find_glyph(c, bold)",
            "                .map(|g| (g.adv_16 as f32 / 16.0) * scale)",
            "                .unwrap_or(size * 0.5)",
            "        })",
            "        .sum()",
            "}",
            "",
            "pub fn decode_font_atlas_alpha() -> Vec<u8> {",
            "    let mut out = Vec::with_capacity((FONT_ATLAS_WIDTH * FONT_ATLAS_HEIGHT) as usize);",
            "    let mut i = 0;",
            "    while i + 1 < FONT_ATLAS_RLE.len() {",
            "        out.resize(",
            "            out.len() + FONT_ATLAS_RLE[i] as usize,",
            "            FONT_ATLAS_RLE[i + 1],",
            "        );",
            "        i += 2;",
            "    }",
            "    out",
            "}",
            "",
            "#[rustfmt::skip]",
            "static FONT_ATLAS_RLE: &[u8] = &[",
        ]
    )
    for idx in range(0, len(rle), 24):
        chunk = ", ".join(str(b) for b in rle[idx : idx + 24])
        lines.append(f"    {chunk},")
    lines.append("];")
    return "\n".join(lines) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Generate RLE-compressed GL_ALPHA font atlas for twitch-render."
    )
    parser.add_argument("--regular", default=None, help="Path to regular TTF font")
    parser.add_argument("--bold", default=None, help="Path to bold TTF font")
    parser.add_argument("--size", type=int, default=54, help="Font size in pixels (default: 54)")
    parser.add_argument("--out", default=str(DEFAULT_OUT), help="Output Rust module path")
    parser.add_argument(
        "--check",
        action="store_true",
        help="Verify output file matches freshly generated atlas without writing",
    )
    args = parser.parse_args()

    reg_path, bold_path = resolve_font_pair(args.regular, args.bold)
    chosen_size = args.size
    atlas_h, glyphs, rle = 0, [], b""
    for sz in [args.size, 50, 48, 46, 44, 42, 40]:
        try:
            atlas_h, glyphs, rle = pack_atlas(reg_path, bold_path, sz)
            chosen_size = sz
            break
        except RuntimeError:
            continue
    else:
        raise RuntimeError(f"Could not fit font atlas into {ATLAS_W}x{MAX_ATLAS_H}")

    code = generate_rust(
        atlas_h,
        chosen_size,
        glyphs,
        rle,
        Path(reg_path).name,
        Path(bold_path).name,
    )
    out_path = Path(args.out)

    if args.check:
        if not out_path.is_file():
            print(f"FAIL: missing {out_path}", file=sys.stderr)
            return 1
        existing = out_path.read_text(encoding="utf-8")
        if existing != code:
            print(
                f"FAIL: {out_path} is out of date (regenerate with scripts/gen_font_atlas.py)",
                file=sys.stderr,
            )
            return 1
        print(
            f"OK: {out_path} fresh ({ATLAS_W}x{atlas_h}, size={chosen_size}px, "
            f"glyphs={len(glyphs)}, rle={len(rle)} B)"
        )
        return 0

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(code, encoding="utf-8")
    print(
        f"Wrote {out_path} ({ATLAS_W}x{atlas_h}, size={chosen_size}px, "
        f"glyphs={len(glyphs)}, rle={len(rle)} B, decoded={ATLAS_W * atlas_h} B)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

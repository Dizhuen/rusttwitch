#!/usr/bin/env python3
"""Generate LG webOS PNG icons (80x80, 130x130) and 1920x1080 splash screen for org.rusttwitch.app."""
from __future__ import annotations

import argparse
import shutil
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

SPLASH_SIZE = (1920, 1080)
SPLASH_BG = (0x0E, 0x0E, 0x10, 0xFF)
BRAND_PURPLE = (0x91, 0x46, 0xFF, 0xFF)
SPLASH_LOGO_SIZE = 280


def render_fallback_icon(out_path: Path, width: int, height: int) -> None:
    img = Image.new("RGBA", (width, height), BRAND_PURPLE)
    draw = ImageDraw.Draw(img)
    pad = max(4, width // 6)
    draw.rectangle([pad, pad, width - pad, height - pad], outline=(255, 255, 255, 255), width=max(2, width // 16))
    eye_w = max(2, width // 14)
    eye_h = max(6, height // 4)
    draw.rectangle([width // 2 - eye_w * 2, height // 3, width // 2 - eye_w, height // 3 + eye_h], fill=(255, 255, 255, 255))
    draw.rectangle([width // 2 + eye_w, height // 3, width // 2 + eye_w * 2, height // 3 + eye_h], fill=(255, 255, 255, 255))
    img.save(out_path, format="PNG")


def render_svg_to_png(svg_path: Path, out_path: Path, width: int, height: int) -> None:
    rsvg = shutil.which("rsvg-convert")
    if rsvg is None:
        render_fallback_icon(out_path, width, height)
        return
    subprocess.run(
        [rsvg, "--width", str(width), "--height", str(height), "--format", "png", "--output", str(out_path), str(svg_path)],
        check=True,
    )
    with Image.open(out_path) as img:
        img.convert("RGBA").save(out_path, format="PNG")


def generate_assets(svg_path: Path, out_dir: Path) -> None:
    out_dir.mkdir(parents=True, exist_ok=True)
    render_svg_to_png(svg_path, out_dir / "icon80.png", 80, 80)
    render_svg_to_png(svg_path, out_dir / "icon130.png", 130, 130)

    with tempfile.TemporaryDirectory() as tmpdir:
        logo_path = Path(tmpdir) / "splash_logo.png"
        render_svg_to_png(svg_path, logo_path, SPLASH_LOGO_SIZE, SPLASH_LOGO_SIZE)
        canvas = Image.new("RGBA", SPLASH_SIZE, SPLASH_BG)
        with Image.open(logo_path) as logo_img:
            logo = logo_img.convert("RGBA")
            x = (SPLASH_SIZE[0] - logo.width) // 2
            y = (SPLASH_SIZE[1] - logo.height) // 2
            canvas.alpha_composite(logo, (x, y))
        canvas.convert("RGB").save(out_dir / "splashBackground.png", format="PNG", optimize=True)


def main() -> int:
    script_dir = Path(__file__).resolve().parent
    repo_root = script_dir.parent.parent
    parser = argparse.ArgumentParser(description="Generate webOS PNG icons and splash screen.")
    parser.add_argument("--svg", type=Path, default=repo_root / "packaging" / "icons" / "rusttwitch.svg")
    parser.add_argument("--out-dir", type=Path, default=script_dir / "assets")
    args = parser.parse_args()
    generate_assets(args.svg, args.out_dir)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

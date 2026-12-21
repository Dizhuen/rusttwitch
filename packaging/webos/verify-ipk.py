#!/usr/bin/env python3
"""Verify org.rusttwitch.app webOS 3.5 .ipk structure, appinfo.json, PNG assets, and ELF binary."""
from __future__ import annotations

import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path
from PIL import Image

REQUIRED_APPINFO_FIELDS = [
    "id", "version", "vendor", "type", "main", "title",
    "icon", "largeIcon", "splashBackground", "iconColor",
    "bgColor", "resolution", "supportGIP", "requiredPermissions",
]


def main() -> int:
    if len(sys.argv) != 2:
        print(f"Usage: {sys.argv[0]} <path/to/org.rusttwitch.app_*.ipk>", file=sys.stderr)
        return 2
    ipk = Path(sys.argv[1]).resolve()
    if not ipk.is_file():
        print(f"FAIL: IPK not found: {ipk}", file=sys.stderr)
        return 1

    members = subprocess.check_output(["ar", "t", str(ipk)], text=True).strip().splitlines()
    assert members == ["debian-binary", "control.tar.gz", "data.tar.gz"], f"Unexpected ar order: {members}"

    with tempfile.TemporaryDirectory() as tmp:
        tmp_path = Path(tmp)
        subprocess.run(["ar", "x", str(ipk)], cwd=tmp_path, check=True)
        assert (tmp_path / "debian-binary").read_text() == "2.0\n", "Bad debian-binary"

        with tarfile.open(tmp_path / "control.tar.gz", "r:gz") as tf:
            tf.extractall(tmp_path / "control")
        with tarfile.open(tmp_path / "data.tar.gz", "r:gz") as tf:
            tf.extractall(tmp_path / "data")

        app_dir = tmp_path / "data/usr/palm/applications/org.rusttwitch.app"
        pkg_info = tmp_path / "data/usr/palm/packages/org.rusttwitch.app/packageinfo.json"
        assert pkg_info.is_file(), "Missing packageinfo.json (ares-package required)"

        appinfo = json.loads((app_dir / "appinfo.json").read_text())
        for field in REQUIRED_APPINFO_FIELDS:
            assert field in appinfo, f"Missing appinfo.json field: {field}"
        assert "disableBackHistoryAPI" not in appinfo, "Deprecated disableBackHistoryAPI forbidden"
        assert appinfo["id"] == "org.rusttwitch.app"
        assert appinfo["main"] == "rusttwitch"

        binary = app_dir / "rusttwitch"
        assert binary.is_file(), "Missing rusttwitch binary"
        magic = binary.read_bytes()[:5]
        assert magic[:4] == b"\x7fELF" and magic[4] == 1, "Binary must be ELF32"

        lib_dir = app_dir / "lib"
        if lib_dir.exists():
            for p in lib_dir.iterdir():
                assert not p.name.startswith("libstdc++.so"), f"Forbidden C++ runtime bundled: {p.name}"

        for name, expected_size in [("icon80.png", (80, 80)), ("icon130.png", (130, 130)), ("splashBackground.png", (1920, 1080))]:
            with Image.open(app_dir / name) as img:
                assert img.size == expected_size, f"{name} size {img.size} != {expected_size}"

        cacert = app_dir / "cacert.pem"
        assert cacert.is_file() and cacert.stat().st_size > 1000, "Missing or empty cacert.pem"

    print(f"PASS: verified {ipk.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env bash
set -euo pipefail

# Packages org.rusttwitch.app into a webOS 3.5 .ipk via @webos-tools/cli (ares-package).
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"

BINARY="${1:-${REPO_ROOT}/target/armv7-unknown-linux-gnueabi/release/rusttwitch}"
OUT_DIR="${2:-${REPO_ROOT}/dist}"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

if [[ ! -f "${BINARY}" ]]; then
    echo "Error: ARMv7 binary not found at ${BINARY}" >&2
    exit 1
fi

mkdir -p "${OUT_DIR}" "${STAGE_DIR}/lib"
if [[ -n "${RUSTTWITCH_APP_VERSION:-}" ]]; then
    python3 - "${SCRIPT_DIR}/appinfo.json" "${STAGE_DIR}/appinfo.json" "${RUSTTWITCH_APP_VERSION}" << 'PYVER'
import json, sys
data = json.load(open(sys.argv[1], encoding="utf-8"))
data["version"] = sys.argv[3]
with open(sys.argv[2], "w", encoding="utf-8") as f:
    json.dump(data, f, indent=2, ensure_ascii=False)
    f.write("\n")
PYVER
else
    cp "${SCRIPT_DIR}/appinfo.json" "${STAGE_DIR}/appinfo.json"
fi

cp "${BINARY}" "${STAGE_DIR}/rusttwitch"
chmod 0755 "${STAGE_DIR}/rusttwitch"

if command -v arm-webos-linux-gnueabi-strip >/dev/null 2>&1; then
    arm-webos-linux-gnueabi-strip --strip-unneeded "${STAGE_DIR}/rusttwitch" || true
fi

python3 "${SCRIPT_DIR}/generate-icons.py" --out-dir "${STAGE_DIR}"

if [[ -f /etc/ssl/certs/ca-certificates.crt ]]; then
    cp /etc/ssl/certs/ca-certificates.crt "${STAGE_DIR}/cacert.pem"
fi

# Do NOT bundle sysroot libSDL2-2.0.so.0 (buildroot SDL2 only has the dummy video driver);
# LG webOS 3.5 provides the real Wayland/LSM /usr/lib/libSDL2-2.0.so.0 at runtime.
rm -f "${STAGE_DIR}/lib"/libSDL2*.so*

if ls "${STAGE_DIR}/lib"/libstdc++.so* >/dev/null 2>&1; then
    echo "Error: libstdc++.so* must not be bundled in lib/" >&2
    exit 1
fi

ares-package --no-minify -o "${OUT_DIR}" "${STAGE_DIR}"
echo "Packaged IPK in ${OUT_DIR}:"
ls -lh "${OUT_DIR}"/*.ipk

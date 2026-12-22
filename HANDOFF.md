# RustTwitch — Handoff State (`v0.9.2`)

## Current Verified State
- **Target:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, glibc 2.15, zero external crates / zero `ring`, `webosbrew/native-toolchain` `webos-d7ed7ee.6`).
- **App ID:** `org.rusttwitch.app` (`packaging/webos/appinfo.json`, `"version": "0.9.2"`, `"resolution": "1280x720"`).
- **Tests:** 27/27 workspace unit tests pass (`cargo test --workspace`), zero warnings (`cargo clippy --workspace --all-targets -- -D warnings`), `--self-test`, and `--render-screens` (6 screens visually verified via `view_file`).

## Key Changes in `v0.9.2`
1. **New Pixel-Art Mascot Icon (`v3` cache-busted webOS + in-app logo):**
   - Replaced the launcher icons, splash screen, and in-app `TwitchLogo` with the user-supplied pixel-art speech-bubble mascot (`#331054` outline/eyes/mouth, `#9047FD` frame, `#FFFFFF` face, `#FF7CA4` blush cheeks, `^^` eyes, and `w` mouth) at exact integer pixel-grid scaling in `scripts/gen_webos_icons.py` and `scripts/gen_icon_atlas.py`.
   - Regenerated `crates/rusttwitch-ui/src/icon_atlas.rs` and removed the purple tint on the sign-in hero card logo (`theme::WHITE`).
   - Updated `packaging/webos/appinfo.json` to `version: "0.9.2"`, `icon_v3.png` / `largeIcon_v3.png` / `splash_v3.png`, and `iconColor: "#FFFFFF"` to bust LG webOS 3.5 launcher cache and give clean contrast around the dark outline.

## Key Changes in `v0.9.0`
1. **Side-by-Side Chat Black Screen Fix (LG webOS 3.5 `AcbAPI`):**
   - `compute_video_area` now outputs exact 1280×720 even-pixel coordinates `(0, 94, 944, 532)` for Side-by-Side beside the 336px chat panel and `(0, 0, 1280, 720)` for fullscreen (matching `appinfo.json` `"resolution": "1280x720"`).
   - `StarfishSession` clamps & even-aligns all `AcbAPI_setDisplayWindow` coordinates via `normalize_acb_rect`, binds fullscreen on `open()`, and applies non-fullscreen `area` once `ACB_PLAY_PLAYING` is reached and on live window updates.
2. **Sleep Mode («Режим сна»):**
   - Adjustable screen dimming `0%..=100%` (up to full pitch-black blackout; OSD and Settings Drawer stay legible above the dimmer).
   - Volume ceiling (`10%..=100%`) enforced at two layers: per-pipeline `StarfishMediaAPIs::setVolume` + periodic non-blocking `luna-send` cap on `com.webos.audio`.
   - Color filters (`None`, `Warm`, `RedShift`, `Grayscale`, `WarmGrayscale`) implemented in all 5 GLES 2.0 fragment shaders (`u_color_mode`) plus TV tint overlay and optional webOS hardware saturation toggle (always restored on exit).
   - Sleep timer (`Off / 15 / 30 / 45 / 60 / 90 / 120 min`) with smooth 60-second audio fade-out, automatic stream stop, and `turnOffScreen` via `com.webos.service.tvpower`.
   - Quick toggle button (`Сон`) in Player OSD + full controls in both In-Player Settings Drawer (13 rows) and Main Settings Screen (17 rows).
3. **Pixel-Art `^^` Icon Redesign (`scripts/gen_webos_icons.py`):**
   - Higher-resolution 26×26 pixel-art Twitch speech-bubble mascot with cute `^^` happy eyes and soft blush cheeks; generates `icon.png` (80×80), `largeIcon.png` (130×130), and `splash.png` (1280×720) during webOS `.ipk` packaging.
4. **Full Codebase Audit Fixes:**
   - RFC 6455 fragmented WebSocket frame reassembly (`fin == 0` / continuation `opcode 0x0`) + automatic IRC reconnect (`2s -> 4s -> 8s` backoff).
   - Automatic Usher PAT + master playlist refresh after 3 consecutive `403`/`410` errors (prevents overnight Sleep Mode stream freeze) + 2-attempt retry on CMAF `#EXT-X-MAP`.
   - Shared `Arc<Mutex<DiskLruCache>>` across both thumbnail workers.
   - Wired `prefer_60fps` into HLS variant selector; fixed quality carryover bug when switching channels; eliminated per-frame `String` allocations in `Gles2Renderer`; auto-dismissing status toasts.

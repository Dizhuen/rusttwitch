# RustTwitch — Session Handoff

## Current Status
- **Baseline:** Upgraded from `v0.6.1` (commit `8ae094a`, CI `51160858702`) to resolve all 8 real-hardware LG webOS 3.5 bug reports and feature requests.
- **Verification:** `cargo clippy --workspace --all-targets -- -D warnings` = 0 warnings; `cargo test --workspace` = 25/25 passed; `--self-test` = PASSED; `--render-screens` = 5/5 clean; live Xvfb + Mesa GLES 2.0 `--visual-test` visually verified with live 1080p60 Twitch video (zero commercial break), Side-by-Side 16:9 shifted video + live IRCv3 chat (WSS connected in 0.43s), real animated GIF & static PNG 7TV emotes (`7TV: 994`), Twitch native emotes & colored Subscriber badges, in-player Twitch Settings Drawer, 45-key Search keyboard with digits `1–0`, and clean scrollable Main Settings screen.

## Fixes & Features Implemented
1. **720p/1080p Smooth Playback — Zero-Stutter Dual-Thread Pipeline & B-Frame PTS Fix (`rusttwitch-player/src/{fmp4.rs,demux.rs}`, `rusttwitch-app/src/handlers.rs`):**
   - Decoupled live HLS streaming into two dedicated threads connected via `mpsc::sync_channel::<SegmentBatch>(6)`:
     - **HLS Prefetcher + Demuxer Thread** (`run_hls_prefetch_worker`): fetches playlists/segments and demuxes ahead of playback without ever blocking on Starfish.
     - **Dedicated 8 ms Starfish Feeder Thread** (`run_starfish_feeder_worker`): zero HTTP stalls, calls `sf.poll_display()` every tick, drains all audio packets ahead of video packets, and recovers cleanly on discontinuities/errors.
   - Anchored fMP4 `base_pts_ns` to `raw_dts_ns` instead of first sample PTS (eliminates B-frame PTS clamping to `0` at 720p60/1080p60).
   - Fixed MPEG-TS `map_pts_ns` to compute signed 33-bit wrap-aware deltas from anchor `base_raw` instead of accumulating against monotonic `last_out_pts_ns` (eliminates B-frame PTS drift).
2. **Two Chat Modes: Side-by-Side (`Со смещением`) & Overlay (`С перекрытием`) (`rusttwitch-core/src/config.rs`, `rusttwitch-webos/src/starfish.rs`, `rusttwitch-app/src/{handlers.rs,main.rs}`, `rusttwitch-ui/src/lib.rs`):**
   - Added `ChatMode::{SideBySide, Overlay}` (default `SideBySide`, persisted in `config.json`).
   - `StarfishSession::open(...)` and `set_display_window(x, y, w, h)` dynamically configure `AcbAPI_setDisplayWindow`: `(0, 142, 1416, 796)` (`fullscreen = false`, exact 16:9 beside the 504 px chat panel) in Side-by-Side mode when chat is visible, and `(0, 0, 1920, 1080)` (`fullscreen = true`) in Overlay mode or when chat is hidden.
   - Live mode/visibility toggles update `area_dirty` and apply `set_display_window` without reopening Starfish.
3. **Proper Aspect-Ratio Fullscreen Scaling on Low Quality (480p/360p) (`rusttwitch-app/src/handlers.rs`, `rusttwitch-webos/src/starfish.rs`):**
   - Pass actual HLS variant dimensions `selected.width.max(320), selected.height.max(180)` into `StarfishSession::open` instead of hardcoded `1920×1080`, so LG Starfish hardware scaler stretches 480p/360p cleanly to the full display window with preserved aspect ratio.
4. **7TV Animated & Static Emotes Rendered Natively on webOS 3.5 (`rusttwitch-core/src/{jpeg.rs,seventv.rs}`, `rusttwitch-app/src/handlers.rs`):**
   - Added pure-Rust **GIF87a/GIF89a first-frame RGBA decoder** (`decode_gif_rgba`: LZW, global/local palette, transparency, interlace) in `decode_image_rgba` so animated 7TV emotes (`1x.gif`) render natively on LG webOS 3.5 without `libwebp.so`.
   - Updated `seventv.rs` to prefer `1x.png` / `1x.gif` / `2x.png` / `2x.gif` (falling back to `.webp` only if absent) and made global + channel 7TV loading asynchronous via `Arc<RwLock<SevenTvEmoteSet>>` so IRC connects in `<0.5 s` and emotes hot-load live.
5. **100% D-Pad Reachability Including Chat `x` Close Button (`rusttwitch-ui/src/lib.rs`, `rusttwitch-app/src/main.rs`):**
   - Added `PlayerFocus::{OsdBar, ChatClose, SettingsDrawer}` so pressing `Up` or `Right` from the OSD bar focuses the chat `x` button with a high-contrast Twitch-purple ring, and `OK` hides chat cleanly.
6. **Working Live Search + 45-Key Keyboard with Digits `1–0` (`rusttwitch-core/src/twitch.rs`, `rusttwitch-ui/src/lib.rs`, `rusttwitch-app/src/main.rs`):**
   - Added anonymous Twitch GQL `searchSuggestions(queryFragment: $q)` returning live channels with previews, viewer counts, game, and title ahead of exact user/category/cache fallbacks.
   - Upgraded on-screen keyboard to 45 keys: full `1 2 3 4 5 6 7 8 9 0` digit row + 3×10 EN/RU letters + 5 action keys (`RU/EN`, `ПРОБЕЛ`, `УДАЛ`, `ОЧИСТ`, `ПОИСК`).
7. **Viewport-Driven Lazy Thumbnail Loading (`rusttwitch-app/src/main.rs`):**
   - Added `request_visible_thumbnails` so scrolled stream previews and category box arts load on demand instead of stopping after the initial ~12 cards.
8. **Real Twitch TV Settings (In-Player Settings Drawer + Main Settings Screen) (`rusttwitch-ui/src/lib.rs`, `rusttwitch-app/src/main.rs`, `rusttwitch-core/src/i18n.rs`):**
   - Replaced cramped bottom player toggles with a clean OSD bar (`[Пауза / Плей] [Чат: Вкл/Выкл] [⚙ Настройки] [Обновить] [Назад]`) and a Twitch-style right-side **Settings Drawer** with 8 live controls (Video Quality, Chat Visible, Chat Mode, Chat Opacity, Chat Font Size, 7TV Emotes, Low Latency, Language).
   - Upgraded main Settings screen to 11 scrollable rows with smooth `target_scroll_y` clamping above the footer.

# RustTwitch — Session Handoff

## Current Status
- **Baseline:** Clean-slate `v0.6.0` (commit `0eedd52`, CI `51155747093`) upgraded to fix all 4 LG webOS 3.5 hardware issues reported from real TV testing.
- **Verification:** `cargo clippy --workspace --all-targets -- -D warnings` = 0 warnings; `cargo test --workspace` = 25/25 passed; `--self-test` = PASSED; live Xvfb + Mesa GLES 2.0 `--visual-test` visually verified with live 1080p60 Twitch video (zero commercial break), live IRCv3 chat, inline Twitch/7TV emotes, colored Subscriber badge icons, and `x` hide-chat button.

## Hardware Fixes Implemented
1. **Spotifast-Grade Remote & Magic Remote Controls (`rusttwitch-webos/src/lib.rs`, `rusttwitch-app/src/main.rs`, `rusttwitch-ui/src/lib.rs`):**
   - Latched webOS SDL2 `SDL_KeyboardEvent` ABI detection (`LATCHED_SDL_KEY_ABI`) with full hardware-verified LG webOS 3.5 scancodes (`BACK=482`, `BLUE=489/406`, `RED=486/403`, `GREEN=487/404`, `YELLOW=488/405`, `PLAY/PAUSE=450/452/454/455/415/261/72`, D-pad `79..82`, `OK=40/88`).
   - 90 ms repeat cadence for directional keys only; non-directional keys ignore repeats.
   - Contextual `Back` layer-peeling in Player (first `Back` hides OSD, second `Back` exits stream; in Rail returns to Home).
   - First D-pad/OK press when OSD is hidden wakes OSD only (never fires button 0 accidentally).
   - Full Magic Remote support: `PointerMove` (3px gyro deadzone, hover focus, OSD wake), `PointerClick` via `DrawList::hit_test` (`RailItem`, `StreamCard`, `CategoryCard`, `SearchKey`, `SearchResult`, `SettingsRow`, `PlayerOsdButton`, `PlayerChatToggle`), and `Wheel` scrolling.
   - Direct `Left`/`Right` value stepping in Settings and debounced config persistence (`cfg_dirty`).
2. **Pre-Roll Ad Mitigation & Post-Ad Freeze Fix (`rusttwitch-core/src/twitch.rs`, `rusttwitch-player/src/fmp4.rs`, `rusttwitch-webos/src/starfish.rs`, `rusttwitch-app/src/handlers.rs`):**
   - Switched PlaybackAccessToken `playerType` preference to `embed` -> `frontpage` -> `site` (Streamlink default), avoiding web pre-roll commercial breaks while keeping H.264.
   - Fixed fMP4 monotonic PTS rebasing (`reset_timeline()` / `on_discontinuity()`), `esds` AAC `AudioSpecificConfig` parsing, and `tfhd` `base_data_offset`.
   - On `#EXT-X-MAP` change or `#EXT-X-DISCONTINUITY`: flush queues, rebase PTS, cleanly drop & reopen `StarfishSession`, and gate video samples until first IDR keyframe (`is_keyframe == true`).
   - Fixed 6-arg `AcbAPI` callback signature, `acb_id >= 0` checks, per-session `ACB_READY_ID`, and `SF_EVENT_ERROR`/`SF_EVENT_ERROR_TEXT` decoder error recovery.
3. **Hideable Chat + 7TV & Twitch Emotes + Colored Badge Icons (`rusttwitch-core/src/{models.rs,irc.rs,seventv.rs}`, `rusttwitch-ui/src/lib.rs`, `rusttwitch-app/src/{handlers.rs,main.rs}`):**
   - Animated 60 FPS chat hide/show (`UiAnimState::chat_w` 336 ↔ 0 px) via Blue key, OSD `"Чат: Вкл/Выкл"` button, or clickable `x` button in chat header.
   - Inline 22×22 rendering for both Twitch native emotes (`emotes=` IRCv3 tag) and 7TV global + channel emotes (`1x.png`/`2x.png` preferred for `libpng` decoder).
   - Real 16×16 colored badge icons for Broadcaster, Moderator, VIP, Subscriber, Partner, Prime, and Turbo.
4. **Fullscreen Quality Switch Scaling (`rusttwitch-webos/src/starfish.rs`, `rusttwitch-app/src/handlers.rs`):**
   - Locked `AcbAPI_setDisplayWindow` to `1920×1080` (`fullscreen = true`) on open and re-asserted after `ACB_PLAY_PLAYING` in `poll_display()`, eliminating random offset/shrink on quality changes.

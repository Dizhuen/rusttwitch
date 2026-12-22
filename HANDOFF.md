# RustTwitch — Handoff & Current Verified State

Last updated: 2026-12-22
Version: `v0.6.0` (clean-slate zero-dependency rebuild modeled 1:1 on `Dizhuen/RustTube`)

## Verified Passing Gates
- **Zero external crates:** `Cargo.lock` contains only the 5 workspace crates (`rusttwitch-core`, `rusttwitch-player`, `rusttwitch-ui`, `rusttwitch-webos`, `rusttwitch-app`). Zero `ring`, zero `rustls`, zero `tokio`, zero `glibc_compat.c`.
- `cargo clippy --workspace --all-targets -- -D warnings`: **0 warnings, 0 errors**.
- `cargo test --workspace`: **25/25 unit tests passing** (GQL/Usher URL, HLS master/media + `#EXT-X-MAP`, MPEG-TS demuxer, CMAF fMP4 demuxer, IRCv3 parser, 7TV parser, JSON/JPEG/PNG/WebP, ByteBoundedLru, DiskLruCache, SHA-256).
- `rusttwitch '{"launchedFrom":"home"}' --self-test`: **PASSED** (verifies LG webOS SAM JSON launch-parameter resilience).
- **Live Xvfb + Mesa GLES 2.0 Visual Verification (`--visual-test`):**
  - `01_home_live.png`: verified live Twitch GQL top streams + thumbnails + Russian Roboto UI + Cairo vector icons.
  - `02_player_live_stream.png`: verified live decoded H.264 stream (`1080p60` CMAF fMP4 init + media segments) + live Twitch IRCv3 chat over `wss://irc-ws.chat.twitch.tv:443` + `7TV` channel emotes (`994` loaded) + auto-hiding Russian OSD.

## Key Runtime Findings Baked Into Code
1. **Twitch GQL `PlaybackAccessToken_Live`:** Declaring unused `$vodID`/`$isVod` variables causes Twitch GQL to reject the operation with validation errors; `request_pat` now declares only `$login`, `$playerType`, and `$platform`.
2. **Twitch Usher HLS v6 CMAF fMP4 (`#EXT-X-MAP`):** Twitch Usher now delivers CMAF fMP4 (`#EXT-X-MAP` init segment + `emsg`/`moof`/`mdat`) on live streams. `rusttwitch-player` now supports **both** classic MPEG-TS (`LiveTsDemuxer`) and CMAF fMP4 (`LiveFmp4Demuxer`), routing automatically per segment into LG webOS 3.5 `StarfishSession::feed_packet` (H.264 Annex-B + AAC ADTS) and `DesktopFfmpegDecoder`.
3. **Twitch IRCv3 over WSS (`wss://irc-ws.chat.twitch.tv:443`):** Raw port 6697 can fail behind proxies/firewalls; `TwitchWsClient` implements zero-dependency RFC 6455 WebSocket framing over dynamically loaded OpenSSL (`libssl.so.1.1`/`libssl.so.3`) with `poll()` + `SSL_pending()` so short stop-poll timeouts never trip `SSL_ERROR_SYSCALL`.

## LG webOS 3.5 Packaging & CI Contract
- Workflow: `.github/workflows/webos-release.yml`
  - `test` job (`ubuntu-24.04`): `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `--self-test`.
  - `build-webos-ipk` job (`ubuntu-24.04-arm`): `webosbrew/native-toolchain` (`webos-d7ed7ee.6`), target `armv7-unknown-linux-gnueabi`, `RUSTFLAGS="-C link-arg=-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib"`, bundles `libcurl.so.4`, `libssl.so.1.1`, `libcrypto.so.1.1`, `cacert.pem` (NEVER `libSDL2-2.0.so.0`), `umask 022`, `@webos-tools/cli@3.2.6` `ares-package`, auto-SemVer GitHub Release.

## Next Recommended Improvements (Post-v0.6.0)
- Inline 7TV emote bitmap rendering directly inside chat message rows (currently emote set is loaded and counted; next step is texture-caching top emote thumbnails).
- Full Contour A OAuth Device Code Flow UI modal in Settings (backend `start_device_auth` / `poll_device_auth` / `fetch_followed_live_streams` already implemented in `rusttwitch-core/src/twitch.rs`).
- VOD & Clips playback tabs.

# AGENTS.md — RustTwitch Engineering Invariants (LG webOS 3.5)

> **MANDATORY RULE**: Always read `AGENTS.md`, `PLAN.md`, and `HANDOFF.md` before making changes, and update `HANDOFF.md` after every milestone. Never violate any invariant below.

## 1. Proven LG webOS 3.5 Runtime Foundation (1:1 Parity with `Dizhuen/RustTube`)

`RustTwitch` (`org.rusttwitch.app`) is built on the exact proven-working LG webOS 3.5 native Rust runtime from `Dizhuen/RustTube`:

1. **Zero External Crates (`std`-only Workspace)**:
   - **NO `ring`**, **NO `rustls`**, **NO `tokio`**, **NO `getrandom`**, **NO `libc`**, **NO `glibc_compat.c` / `--wrap=syscall`**.
   - Every crate in `crates/*` has zero external crates. All networking, TLS, JSON, JPEG/PNG decoding, LRU caching, threading, and SDL2/GLES2/Starfish FFI use `std` + runtime `dlopen`/`dlsym`.
   - Why: `v0.5.0–v0.5.2` crashed immediately on launch on real LG webOS 3.5 hardware due to `ring`/`getrandom`/`tokio`/`openlgtv/buildroot-nc4` ABI & `glibc_compat.c` NEON/VFP mismatches.
2. **Exact Cross-Compilation Toolchain**:
   - CI Runner: `ubuntu-24.04-arm` (`dtolnay/rust-toolchain@stable`, `edition = "2021"`, `targets: armv7-unknown-linux-gnueabi`).
   - SDK: `webosbrew/native-toolchain` release `webos-d7ed7ee.6` (`arm-webos-linux-gnueabi_sdk-buildroot_linux-aarch64.tar.bz2`, SHA256 `45a2d12ff557457d92cde4fddaa77a6f1090fca03adc43bb74397e5e0c379501`).
   - Linker & Flags:
     - `CARGO_TARGET_ARMV7_UNKNOWN_LINUX_GNUEABI_LINKER=/home/runner/webos-sdk/bin/arm-webos-linux-gnueabi-gcc`
     - `RUSTFLAGS="-C link-arg=-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib"`
   - **NO `.cargo/config.toml`**, **NO `-C target-cpu=cortex-a9`**, **NO `-C target-feature=+neon,+vfp3,-soft-float`**.
   - Release profile: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.
3. **Exact Packaging & Bundled Libraries**:
   - Always run `umask 022` before staging/packaging.
   - Bundle **ONLY** from `$SYSROOT/usr/lib/`: `libcurl.so.4`, `libssl.so.1.1`, `libcrypto.so.1.1` into `lib/`, plus `/etc/ssl/certs/ca-certificates.crt` as `cacert.pem`.
   - **NEVER** bundle `libSDL2-2.0.so.0` or `libGLESv2.so.2` (use LG webOS system libraries via `dlopen`).
   - Package with `@webos-tools/cli@3.2.6` (`ares-package "$STAGE" -o "$PWD/dist"`).
   - `appinfo.json`: `type: "native"`, `main: "rusttwitch"`, `resolution: "1280x720"`, `supportGIP: false`, `requiredPermissions: ["time.query", "activity.operation", "media.operation", "audio.operation"]`.

## 2. Startup & Crash-Safety Invariants

1. **Line 1 Panic Hook**: Install a panic hook writing `/tmp/rusttwitch_crash.log` at the very start of `main()`.
2. **SAM Launch Arguments**: LG webOS SAM passes JSON arguments such as `'{}'` or `'{"launchedFrom":"home"}'`. Never fail or exit on unrecognized positional/JSON CLI arguments.
3. **Non-Blocking Boot**: Never perform blocking network/TLS initialization synchronously before opening `WebOsWindow` and starting the LAN DevMode `/logs` server.
4. **LAN `/logs` Server**: Always run the `std`-only LAN HTTP diagnostic server (`/logs`, `/logs/download`) with 6-digit PIN + `Host`/`Origin` validation + QR code in Settings.

## 3. Graphics, Performance & Input Invariants (Mali-400/450 @ 60 FPS)

1. **Native Surface**: Render at `1280×720` logical resolution on webOS (free hardware LSM upscaling to 1080p/4K).
2. **Single-Upload Double-Buffered VBO**: `Gles2Renderer` uses 2 VBOs (`glBufferData(..., GL_STREAM_DRAW)` once per frame), `glDrawArrays`, `GL_BLEND` with `glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA)`, and `highp` UVs in `alpha_prog` for crisp Cyrillic Roboto glyphs.
3. **True `alpha = 0` Video Punch-Through**: On the Player screen, clear with `[0, 0, 0, 0]` so the Starfish hardware video plane shines through behind the UI overlay and live chat sidebar.
4. **Hard Worker Cap**: Maximum **2** thumbnail/emote decoder worker threads with bounded LRU texture cache (`ByteBoundedLru`) and 24 MB disk cache.
5. **webOS Broken SDL2 ABI & Remote Keys**:
   - Set `SDL_WEBOS_ACCESS_POLICY_KEYS_BACK="true"` and `SDL_WEBOS_ACCESS_POLICY_KEYS_EXIT="true"`.
   - Detect webOS shifted keyboard/pointer struct offsets (`raw[16]==1 && raw[18]==0 && raw[19]==0`).
   - `WEBOS_KEY_EXIT (1001)` MUST map to `Quit` (never `Back`). `WEBOS_KEY_BACK (461)` maps to `Back`.

## 4. Media, Networking & Security Invariants

1. **HTTP/TLS (`rusttwitch-core/src/http.rs`)**: Dynamic `dlopen("libcurl.so.4")` with 8-handle keep-alive pool, `cacert.pem` CA verification, stall detection (`CURLOPT_LOW_SPEED_LIMIT=1024`, `CURLOPT_LOW_SPEED_TIME=8`), and `reset_connections()` on HTTP 403/410.
2. **Twitch IRCv3 TLS (`rusttwitch-core/src/tls_stream.rs`)**: Dynamic `dlopen` of bundled `libcrypto.so.1.1` + `libssl.so.1.1` (with `libssl.so.3` fallback on desktop Linux) wrapping `std::net::TcpStream` with SNI (`SSL_CTRL_SET_TLSEXT_HOSTNAME`) and `SSL_set1_host` verification.
3. **Strict Twitch Contour Isolation**:
   - Contour B (`Client-Id: kimne78kx3ncx6brgo4mv6wki5h1ko`): Anonymous GQL directory, categories, channel lookup, and Usher `PlaybackAccessToken` (`supported_codecs=avc1`).
   - Contour A (User OAuth DCF token): Authenticated Following / chat write only. Never leak Contour A OAuth tokens into Contour B requests.
4. **Hardware Video (`rusttwitch-webos/src/starfish.rs`)**:
   - Exact `RustTube` `_ZN17StarfishMediaAPIs*` C++ FFI + `libAcbAPI.so.1` (`player_type=10`, `AcbCallback`, `setMediaId`, `setSinkType(0)`, `setMediaVideoData`, `setState`, `setDisplayWindow`, `finalize`, `destroy`).
   - Exact `{"args":[{"mediaTransportType":"BUFFERSTREAM",...}]}` JSON with `"seperatedPTS": true`, `aacInfo.format: "adts"`, `frequency` in kHz, PTS in nanoseconds.
   - Token-indexed callback registry (zero UAF), `BufferFull`/`Pending` backpressure retry (`8 ms`), and clean `unload()` wait (`<= 2s`) on channel switch.
5. **MPEG-TS Live Demuxer (`rusttwitch-player/src/demux.rs`)**:
   - 33-bit 90 kHz PTS rollover + `#EXT-X-DISCONTINUITY` monotonic rebasing.
   - H.264 Annex-B SPS/PPS caching + IDR keyframe gating before feeding Starfish.
   - AAC ADTS syncword verification + dynamic sample rate/channel detection.
   - Live-edge HLS join (`segments.len().saturating_sub(2)`) + `flush()` at segment end.

## 5. Mandatory Verification Before Release

1. `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. `--self-test` and `--render-screens` offline PNG verification.
3. **Mandatory visual live stream test** in Xvfb + Mesa GLES 2.0 (`--desktop-stream <live_channel>` or live directory + live stream + live IRC chat), visually inspecting captured screenshots.
4. GitHub Actions CI (`test` + `build-webos-ipk` on `ubuntu-24.04-arm`) 100% green + SemVer `.ipk` release published.

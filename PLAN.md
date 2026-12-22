# PLAN.md — RustTwitch Clean-Slate Architecture & Roadmap

## 1. Goal
Rebuild **RustTwitch** (`org.rusttwitch.app`) from scratch as a rock-solid, zero-crash, 60 FPS native Rust Twitch + 7TV TV client for **LG webOS 3.5**, anchored 1:1 on `Dizhuen/RustTube`'s proven zero-crate `std`-only runtime foundation.

## 2. Workspace Layout (5 Crates, Zero External Crates)

```
Cargo.toml                          # Workspace root, edition = "2021", release profile = RustTube
AGENTS.md                           # Non-negotiable LG webOS 3.5 invariants
PLAN.md                             # Architecture & milestone plan
HANDOFF.md                          # Live build/release/test handoff state
crates/
├── rusttwitch-core/                # Platform-agnostic core (zero external crates)
│   └── src/
│       ├── lib.rs                  # Crate exports
│       ├── error.rs                # Error / Result types
│       ├── json.rs                 # Minimal zero-dep JSON parser & builder (from RustTube)
│       ├── jpeg.rs                 # Pure-Rust JPEG + PNG RGBA decoder (from RustTube)
│       ├── cache.rs                # ByteBoundedLru + DiskLruCache (from RustTube)
│       ├── logger.rs               # Ring-buffer + /tmp/rusttwitch.log logger (from RustTube)
│       ├── http.rs                 # Dynamic libcurl.so.4 keep-alive pool + CA bundle (from RustTube)
│       ├── tls_stream.rs           # Dynamic libssl.so.1.1/libssl.so.3 TLS TCP stream for IRCv3
│       ├── models.rs               # StreamInfo, CategoryInfo, ChannelInfo, PlaybackInfo, ChatMessage, Emote
│       ├── config.rs               # Persistent AppConfig (RU/EN, chat settings, quality, OAuth, VRAM cap)
│       ├── i18n.rs                 # Language::{Ru, En} static UI string tables
│       ├── twitch.rs               # Contour B GQL (TopStreams, TopGames, CategoryStreams, Channel, PAT) + Usher avc1 + Contour A OAuth DCF
│       ├── seventv.rs              # 7TV v3 REST global + channel emote sets & chat tokenizer
│       └── irc.rs                  # Twitch IRCv3 parser, anonymous justinfan & OAuth handshake, PING/PONG
├── rusttwitch-webos/               # LG webOS 3.5 platform layer
│   └── src/
│       ├── lib.rs                  # WebOsWindow (SDL2 dlopen, broken-ABI keymap, Wayland EGL) + Gles2Renderer (5 shaders, double-buffered VBO, video texture upload)
│       ├── starfish.rs             # Proven RustTube StarfishMediaAPIs C++ FFI + AcbAPI + BUFFERSTREAM feeder
│       └── ndl.rs                  # Proven RustTube NDL DirectMedia v1 fallback FFI
├── rusttwitch-player/              # Live HLS & MPEG-TS demuxer + playback controller
│   └── src/
│       ├── lib.rs                  # PlayerController, QualityOption, PlaybackState, DesktopFfmpegDecoder
│       ├── hls.rs                  # Master & media M3U8 parser (avc1 preference, discontinuity, ad-break tags)
│       └── demux.rs                # Hardened MPEG-TS H.264/AAC demuxer (33-bit PTS rollover, SPS/PPS + IDR gate, ADTS info)
├── rusttwitch-ui/                  # Pure 1280×720 TV UI (Twitch-purple theme)
│   └── src/
│       ├── lib.rs                  # Theme, NavigationState, UiAnimState (exp_damp), DrawList, QR, Screens (Home, Browse, Search, Following, Player+Chat, Settings)
│       ├── font_atlas.rs           # Generated Roboto Regular+Bold Cyrillic+Latin RLE atlas
│       ├── icon_atlas.rs           # Generated SVG icon atlas (Twitch glitch, nav, player, chat, badges)
│       └── software.rs             # Offline software RGBA/PNG renderer for CI verification
└── rusttwitch-app/                 # Application entry point & orchestration
    └── src/
        ├── main.rs                 # Line-1 panic hook, SAM-safe CLI parser, SDL2/GLES2 loop, mpsc workers, live player+IRC threads
        ├── handlers.rs             # 2-worker ThumbnailLoader (24 MB disk cache), navigation & player handlers
        └── devmode.rs              # std-only LAN HTTP /logs server with 6-digit PIN + Host/Origin checks
packaging/webos/
└── appinfo.json                    # org.rusttwitch.app (1280x720, native, webOS 3.5 permissions)
scripts/
├── compute_release_version.py      # SemVer auto-bump (from RustTube)
├── gen_font_atlas.py               # Roboto Cyrillic+Latin atlas generator
└── gen_icon_atlas.py               # Twitch TV SVG icon atlas generator
.github/workflows/
└── webos-release.yml               # ubuntu-24.04 tests + ubuntu-24.04-arm webosbrew IPK + GitHub Release
```

## 3. UI & Feature Specification (1280×720 Logical Canvas)

- **Palette**: Canvas `#0E0E10`, Elevated Surface `#18181B`, Card `#1F1F23`, Accent Twitch Purple `#9146FF` / Focus `#BF94FF`, Live Red `#EB0400`, Text `#EFEFF1` / Muted `#ADADB8`.
- **Navigation Rail** (collapsible `76px` → `216px` via `exp_damp`):
  1. **Home (Главная)**: Featured live hero + 4-column grid of Top Live Streams with `LIVE` pill, viewer count, category, streamer name, rounded preview thumbnails.
  2. **Browse (Категории)**: Top Categories grid → `OK` opens Category Live Streams, `Back` returns to Categories.
  3. **Search (Поиск)**: TV on-screen keyboard (EN/RU toggle) + direct channel lookup (`user(login)`) + category/stream filtering.
  4. **Following (Отслеживаемое)**: Live followed channels when signed in via OAuth DCF (or clean login prompt when anonymous).
  5. **Settings (Настройки)**: Language (`Русский` / `English`), Chat sidebar toggle & opacity, Stream quality preference, OAuth Device Code Flow login/logout with QR code, DevMode LAN `/logs` URL & PIN.
- **Fullscreen Player (`alpha = 0` Punch-Through)**:
  - Transparent framebuffer over Starfish hardware H.264/AAC plane (on desktop: live `ffmpeg` RGBA texture rendered behind HUD).
  - **Live Chat Sidebar** (right 320px, toggleable with Blue/Info/OSD button): Live Twitch IRCv3 messages with username colors, Broadcaster/Mod/Sub badges, and 7TV v3 emote tag resolution.
  - **Auto-Hiding Twitch-Purple OSD**: Streamer name, title, category, live viewers, Play/Pause, Chat toggle, Quality selector (`Source`, `1080p60`, `720p60`, `480p`, `360p`, `Audio Only`), Refresh stream.

## 4. Verification Milestones

- [ ] **M1 — Foundation**: `rusttwitch-core` (`http.rs`, `tls_stream.rs`, `json.rs`, `jpeg.rs`, `twitch.rs`, `seventv.rs`, `irc.rs`, `i18n.rs`, `config.rs`, `cache.rs`, `logger.rs`) compiling & unit-tested.
- [ ] **M2 — Platform & Media**: `rusttwitch-webos` (`WebOsWindow`, `Gles2Renderer`, `StarfishMediaBackend`, `NdlV1Ffi`) + `rusttwitch-player` (`hls.rs`, `demux.rs`, `DesktopFfmpegDecoder`) compiling & unit-tested.
- [ ] **M3 — UI & App**: `rusttwitch-ui` (Roboto Cyrillic atlas, SVG icon atlas, all 6 screens + chat sidebar + OSD + QR) + `rusttwitch-app` (`main.rs`, `handlers.rs`, `devmode.rs`) compiling & passing `--self-test` + `--render-screens`.
- [ ] **M4 — Live Visual & Stream QA**: Live Twitch directory + real live H.264/AAC stream playback + live IRCv3 chat visually verified via Xvfb + Mesa GLES 2.0 screenshots (`view_file`).
- [ ] **M5 — CI & webOS 3.5 Release**: Push to `Dizhuen/rusttwitch` `main`, confirm `ubuntu-24.04` tests + `ubuntu-24.04-arm` `webosbrew/native-toolchain` IPK build 100% green, verify auto-published SemVer `.ipk` release, update `HANDOFF.md`.

# RustTwitch for LG webOS 3.5

Native zero-dependency Rust Twitch + 7TV TV client for LG webOS 3.5 (`org.rusttwitch.app`), built on the proven zero-ring architecture of `RustTube`:

- **Zero external crates** (`std`-only, zero `ring`, zero `rustls`, zero `tokio`, zero `glibc_compat.c`)
- **LG webOS 3.5 native runtime:** dynamic `libSDL2-2.0.so.0` (system, never bundled) + GLES 2.0 + `StarfishMediaAPIs` (`BUFFERSTREAM`) + `AcbAPI` + bundled `libcurl.so.4`/`libssl.so.1.1`/`libcrypto.so.1.1`
- **Dual-container live HLS player:** supports both CMAF fMP4 (`#EXT-X-MAP` + `moof`/`mdat`) and MPEG-TS (`0x47`), outputting H.264 Annex-B + AAC ADTS
- **Live Twitch IRCv3 chat over WSS:443** (`wss://irc-ws.chat.twitch.tv:443`) + 7TV global/channel emotes
- **Built-in LAN diagnostics:** `http://<TV-IP>:<port>/logs` with 6-digit PIN

See `AGENTS.md`, `PLAN.md`, and `HANDOFF.md` for architecture, invariants, and build/verification commands.

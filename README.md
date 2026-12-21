# rusttwitch (`org.rusttwitch.app`)

Native Rust Twitch TV client with 100% 7TV feature parity for LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Mali-400 MP, GLES 2.0, `glibc 2.12.2`) and desktop/CI.

## Architecture

- Complete architectural specification: [`docs/RFD_0001_0003_COMPLETE.md`](docs/RFD_0001_0003_COMPLETE.md)
- 10-crate DAG workspace following Oxide RFD 79, RFD 397, RFD 400, and RFD 619:
  `twitch-api-versions` -> `twitch-types` -> `twitch-core` -> `{twitch-net, twitch-chat-7tv, twitch-media, twitch-render}` -> `twitch-ui` -> `twitch-webos` -> `twitch-app`.
- Full 7TV parity grounded in `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c` (all 106 `declareConfig` keys, EventAPI v3, BTTV/FFZ providers, zero-width composition, GLES 2.0 paints, ModSlider, ModLogs, UserCard, ChatTrays).

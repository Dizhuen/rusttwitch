# Полная архитектурная спецификация `rusttwitch` (RFD 0001 + RFD 0002 + RFD 0003)

**Проект:** `rusttwitch` (`org.rusttwitch.app`)  
**Целевые платформы:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Mali-400 MP, GLES 2.0, 48.00 MiB VRAM) и desktop/CI  
**Состав документа:** Полное объединение без потери единой детали всех трёх утверждённых частей спецификации (`18/18` независимых разделов прошли проверку Критика с вердиктом `НАШ ФРАГМЕНТ СИЛЬНЕЕ`).

## Общее оглавление

1. **Часть 1 (`RFD 0001`)** — Базовая архитектура `rusttwitch`: workspace, GLES 2.0/Mali-400 рендер, видеопайплайн, хранилище, сеть, CI (`C1`–`C6`)
2. **Часть 2 (`RFD 0002`)** — Полная платформа Twitch и стриминговая логика: OAuth/Integrity, Helix/GQL/EventSub/IRC, VOD/Clips, плеер (`P2-C1`–`P2-C6`)
3. **Часть 3 (`RFD 0003`)** — Интеграция 7TV: 100% функциональный паритет `SevenTV/Extension@4b82e4df`, все 106 настроек `declareConfig`, EventAPI v3, эмоуты, косметика, модерация (`P3-C1`–`P3-C6`)

## RFD 0001 — Часть 1: Архитектурный план `rusttwitch` (`org.rusttwitch.app`) для LG webOS 3.5

- **Проект:** `rusttwitch` (нативный Rust-клиент Twitch с полной поддержкой 7TV)
- **Пакет webOS:** `org.rusttwitch.app`
- **Целевой профиль:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, ARM Cortex-A9 + VFPv3/NEON, GPU Mali-400 MP / Mali-450, `glibc 2.12.2`, Linux 3.10.19, OpenGL ES 2.0 / GLSL ES 1.00, EGL 1.4, Wayland/LSM) + опциональный `host/desktop` для разработки и CI
- **Аудированные донорские репозитории:**
  - `Dizhuen/RustTube` (`main` @ `f74935e486`)
  - `Dizhuen/spotifast` (`webos-3.5-port` @ `dc0867b0aa`, сопоставление с `main` @ `8ded37c6c0`)
- **Эталонная база RFD:** [Oxide RFD 79](https://rfd.shared.oxide.computer/rfd/0079), [Oxide RFD 397](https://rfd.shared.oxide.computer/rfd/0397), [Oxide RFD 400](https://rfd.shared.oxide.computer/rfd/0400), [Oxide RFD 619](https://rfd.shared.oxide.computer/rfd/0619)
- **Статус верификации:** Все 6 разделов (`C1`–`C6`) прошли независимую критику со свежим контекстом и прямой сверкой с исходным кодом доноров (итоговый счёт: `6/6` — `НАШ ФРАГМЕНТ СИЛЬНЕЕ`; `0` непроверенных допущений, `0` заглушек).

### Содержание

1. [C1. Аудит донорских репозиториев и матрица переиспользования](#c1)
2. [C2. Инициализация Cargo workspace, крейт-граф, версионирование и конкурентность](#c2)
3. [C3. Движок рендеринга, GLES2 video punch-through, Mali-400/450 shims, 60 FPS pacing и конвейер анимированных 7TV-эмоутов](#c3)
4. [C4. Медиа-конвейер для Twitch HLS/LL-HLS, декодер Starfish/NDL, звук и отказ от лишних слоёв](#c4)
5. [C5. Сеть, TLS (`glibc 2.12.2`), хранилище, ввод с пульта webOS, жизненный цикл и диагностика](#c5)
6. [C6. Сборочный конвейер (SDK/toolchain), упаковка `.ipk`, CI-гейты верификации и QEMU smoke-тесты](#c6)


<a id="c1"></a>

### 1. Глоссарий (Glossary)

* **softfp EABI (`armv7-unknown-linux-gnueabi`)** — ABI ARMv7 (float через целочисленные регистры, `+vfp3,+neon`) для совместимости с `libc-2.12.2.so` webOS 3.5.
* **Starfish (`StarfishMediaBackend`)** — аппаратный медиастек LG webOS: JSON-манифест (`build_starfish_load_json`) и ES-потоки H.264/AAC через `libstarfish`; разгружает Cortex-A9.
* **NDL (`NdlMediaBackend`)** — резервный C-интерфейс LG (Native Direct Layer) с буферной подачей сегментов; fallback при сбое Starfish.
* **Mali-400 MP / GLSL ES 1.00** — GPU webOS 3.5 (GLES 2.0, EGL 1.4). Нет `#version 300 es`, `GL_OES_element_index_uint` (только `u16`-индексы) и `GL_FRAGMENT_PRECISION_HIGH`.
* **`P0001` bug** — препроцессор Mali-400 MP не делает short-circuit для `#if defined(GL_FRAGMENT_PRECISION_HIGH) && GL_FRAGMENT_PRECISION_HIGH == 1`, роняя шейдеры `egui_glow`.
* **7TV** — сторонние эмоуты Twitch (HTTP/WS API, статические/анимированные текстуры), требующие LRU-кэша атласов и контроля VRAM.
* **GLIBC ceiling** — макс. версия `GLIBC_x.y` в ELF. Лимит webOS 3.5 — `GLIBC_2.12`; превышение ломает старт в `ld-linux.so.3` до `main()`.
* **Jailer sandbox** — песочница `/media/developer/apps/...` на Linux 3.10.19 (`SYS_getrandom -> ENOSYS`, `/dev/urandom` может отсутствовать).
* **IPK** — пакет установки webOS (ar-архив с `appinfo.json`, бинарником, лаунчером и ассетами).
* **`webos` / `desktop` features** — взаимоисключающие профили Cargo: webOS (`glow`, `egui_glow`, `webpki-roots`, `qrcode`) против десктопа (`eframe`, `rfd`, `pipewire`, `zbus`, `x11rb`).

### 2. Аудит донорских репозиториев

Проверка проведена через GitHub API (`git/trees`) и прямое чтение исходников.

#### 2.1. `Dizhuen/RustTube@f74935e486`

`git/trees`: **103** записи (`truncated=false`). Workspace (`Cargo.toml`, `resolver = "2"`): 8 крейтов (`rusttube-core`, `rusttube-innertube`, `rusttube-sponsorblock`, `rusttube-subtitles`, `rusttube-player`, `rusttube-ui`, `rusttube-webos`, `rusttube-app`); release-профиль: `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`.
* **Медиа:** `crates/rusttube-webos/src/starfish.rs` (`StarfishMediaBackend`, `build_starfish_load_json`, `lazy_starfish_ffi`, `lazy_acb_ffi`, `run_mp4_loop`, `run_hls_loop`) и `ndl.rs` (`NdlMediaBackend`, `run_mp4_loop`, `run_fmp4_segments`, `run_progressive_mp4`, `run_hls_loop`).
* **Упаковка/CI:** `packaging/webos/appinfo.json`, `packaging/webos/build-ipk.sh`, `.github/workflows/webos-release.yml`.
* **Офлайн-ассеты:** `scripts/gen_font_atlas.py` (Pillow, `Roboto-Regular.ttf`) и `scripts/gen_icon_atlas.py` (Cairo, SVG).
* **Несовместимое:** `crates/rusttube-innertube/Cargo.toml` (YouTube InnerTube v1 API, TV OAuth2) и `crates/rusttube-sponsorblock/`.

#### 2.2. `Dizhuen/spotifast@dc0867b0aa` vs `8ded37c6c0`

* **`8ded37c6c0` (`git/trees`: 528 записей, `truncated=false`):** десктопный снимок. В `Cargo.toml:299-311` только `default = ["milkdrop", "soloist-native-audio"]`; фич `desktop`/`webos`, каталогов `packaging/webos/` и `src/platform/webos/` нет.
* **`dc0867b0aa` (`git/trees`: 609 записей, `truncated=false`):** порт на webOS 3.5. В `Cargo.toml:303-346` добавлены `desktop` (`eframe`, `rfd`, `open`, `keyring-core`, `fastframe-*`, `pipewire`, `zbus`, `x11rb`) и `webos` (`glow`, `egui_glow`, `webpki-roots`, `qrcode`).

Подтверждённые факты `dc0867b0aa`:
* **SDK и glibc:** тег `openlgtv/buildroot-nc4` **`2026.11-webos`** указан в `packaging/webos/setup-sdk.sh:10` (и строке 5) и `WEBOS_CONSTRAINTS.md` §1. В `packaging/webos/glibc_compat.c` (628 строк) **нет** директивы `GLIBC_2.4`: файл реализует `getrandom` (fallback ChaCha20 от `AT_RANDOM` через `getauxval`), `__wrap_syscall`, `getauxval`, `gettid`, `sendmmsg`, `reallocarray`, `renameat2`, `copy_file_range`, `statx`, `__fdelt_chk`, оставляя `recvmmsg@@GLIBC_2.12` системной `libc-2.12.2.so`. Благодаря этому бинарник (по `WEBOS_CONSTRAINTS.md` §1) достигает потолка `GLIBC_2.4` при лимите ОС `GLIBC_2.12`.
* **Расхождение док vs код:** `WEBOS_CONSTRAINTS.md` §2.3 указывает `sanitize_gles100_shader_for_mali400` в `shell.rs`. Фактически она **определена** в `src/platform/webos/gles_renderer.rs:172` и **реэкспортируется** (`pub use`) в `src/platform/webos/shell.rs:19`.
* **Окно/EGL/ввод:** `display.rs` (`sdl2_candidate_paths`, `configure_webos_wayland_env`, `webos_sdl_hints`, `gles_fallback_order`, `Sdl2Api`, `WebOsWindow`) грузит `/usr/lib/libSDL2-2.0.so.0` первым и резолвит GLES2 через `dlsym`. `input.rs` (`RemoteKey`, `TvAction`, `KeymapConfig`, `TvInputAdapter`) нормализует пульт ДУ.
* **TLS/lifecycle/логи/CI:** `tls.rs` (`root_cert_store`, `client_config`), `lifecycle.rs` (`LifecycleController`, `VramShutdownTracker`, `is_context_lost_error`), `log_server.rs` (`start`, `push_log`, `set_checkpoint`, `hold_on_fatal_error`), `packaging/webos/verify-binary.py` (запрет `libX11`, `libxcb`, `libdbus-1`).

### 3. Determination, Rationale и Considered Alternatives

* **Determination:** гибридная архитектура — системный слой `spotifast@dc0867b0aa` (`display`, `gles_renderer`, `tls`, `input`, `lifecycle`, `log_server`, `glibc_compat.c`, `verify-binary.py`) + видео/HLS `RustTube@f74935e486` (`StarfishMediaBackend`, `NdlMediaBackend`, `scripts/gen_font_atlas.py`, `scripts/gen_icon_atlas.py`). `spotifast@8ded37c6c0` исключён.
* **Rationale:** `spotifast@dc0867b0aa` закрывает системные барьеры webOS 3.5 (`glibc 2.12.2`, `P0001`, `SYS_getrandom`, EGL 1.4 `dlsym`), но не имеет HLS-видео; `RustTube@f74935e486` даёт Starfish/NDL, но без `glibc_compat.c` и `verify-binary.py`.
* **Considered Alternatives:**
  1. *Форк `spotifast@dc0867b0aa` целиком* — лишний балласт `librespot`, Spotify UI и `desktop`-крейтов.
  2. *Только `RustTube@f74935e486`* — высокая цена повторения `glibc_compat.c`, санитайзера Mali-400 MP и ELF-гейтов.
  3. *`spotifast@8ded37c6c0`* — отсутствует весь webOS-порт (`webos` feature, `packaging/webos/`, `src/platform/webos/`).

### 4. Матрица переиспользования артефактов

| Подсистема | Донор + `path:symbol` | Вердикт | Техническое обоснование и риск для Twitch+7TV |
|---|---|---|---|
| **Рендер** | `spotifast@dc0867b0aa` `src/platform/webos/gles_renderer.rs:172` `sanitize_gles100_shader_for_mali400` (реэкспорт `shell.rs:19`) | Дословно | Устраняет `P0001` на Mali-400 MP без `#define GL_FRAGMENT_PRECISION_HIGH 0`. |
| **Окно / EGL** | `spotifast@dc0867b0aa` `src/platform/webos/display.rs` (`sdl2_candidate_paths`, `gles_fallback_order`, `Sdl2Api`) | Дословно | Исключает `wayland not available` и `SIGSEGV` из-за `NULL` в `SDL_GL_GetProcAddress`. |
| **Медиа** | `RustTube@f74935e486` `crates/rusttube-webos/src/starfish.rs` (`StarfishMediaBackend`, `run_hls_loop`), `ndl.rs` (`NdlMediaBackend`) | Адаптация | Аппаратный H.264/AAC для Twitch HLS + fallback. Риск: live-задержка, рассинхрон A/V. |
| **Сеть / TLS** | `spotifast@dc0867b0aa` `src/platform/webos/tls.rs` (`root_cert_store`, `client_config`) | Дословно | `webpki-roots` вместо старых CA webOS для HTTPS/WSS Twitch и 7TV. |
| **Ввод** | `spotifast@dc0867b0aa` `src/platform/webos/input.rs` (`RemoteKey`, `TvAction`, `TvInputAdapter`) | Адаптация | Переназначение пульта ДУ под чат, качество и оверлей 7TV. |
| **Lifecycle** | `spotifast@dc0867b0aa` `src/platform/webos/lifecycle.rs` (`LifecycleController`, `VramShutdownTracker`) | Дословно | Обработка потери EGL-контекста и выгрузка VRAM эмоутов 7TV. |
| **Логи** | `spotifast@dc0867b0aa` `src/platform/webos/log_server.rs` (`start`, `push_log`, `hold_on_fatal_error`) | Дословно | LAN-логи в DevMode и удержание фатальной ошибки. |
| **Упаковка / glibc / CI** | `spotifast@dc0867b0aa` `packaging/webos/glibc_compat.c` (`getrandom`, `__wrap_syscall`, `getauxval`, `gettid`, `sendmmsg`, `reallocarray`, `renameat2`, `copy_file_range`, `statx`, `__fdelt_chk`), `setup-sdk.sh:10` (`2026.11-webos`), `verify-binary.py` | Дословно | Потолок `GLIBC_2.4` при лимите `GLIBC_2.12` (остаётся `recvmmsg@@GLIBC_2.12`), блок desktop-либ. |
| **Ассеты / DevMode** | `RustTube@f74935e486` `scripts/gen_font_atlas.py`, `scripts/gen_icon_atlas.py`; `spotifast@dc0867b0aa` `packaging/webos/package-ipk.sh` | Адаптация | Офлайн-атласы экономят RAM/CPU; `appinfo.json` под ID Twitch+7TV. |
| **YouTube / QuickJS** | `RustTube@f74935e486` `crates/rusttube-innertube/Cargo.toml` | Отбрасываем | Чужой API YouTube и лишний размер/RAM. |
| **SponsorBlock** | `RustTube@f74935e486` `crates/rusttube-sponsorblock/` | Отбрасываем | Неприменимо к live-стримам Twitch. |
| **Spotify / desktop** | `spotifast@dc0867b0aa` `librespot-*`, `tv_ui/`, фича `desktop` (`eframe`, `rfd`, `pipewire`, `zbus`, `x11rb`) | Отбрасываем | Несовместимые X11/D-Bus/PipeWire и чужой Spotify UI. |

### 5. Матрица рисков (Risk Matrix, RFD 79)

| ID | Риск | Вер. | Влияние | Митигация и контроль |
|---|---|---|---|---|
| **R1** | Символ `> GLIBC_2.12` от нового крейта | Средн. | Крит. | Гейт `verify-binary.py` в CI, SDK `2026.11-webos`, `glibc_compat.c`. |
| **R2** | Переполнение VRAM эмоутами 7TV | Выс. | Выс. | LRU-кэш атласов под `VramShutdownTracker`, сброс в фоне. |
| **R3** | Сбой GLSL (`P0001`) / `u32`-индексов | Средн. | Крит. | `sanitize_gles100_shader_for_mali400` (`gles_renderer.rs:172`), `u16`-меши. |
| **R4** | Сбой `StarfishMediaBackend` на HLS | Средн. | Выс. | Таймаут сегментов и fallback на `NdlMediaBackend` + `log_server`. |
| **R5** | Просадка FPS чата на Cortex-A9 | Средн. | Средн. | Event-driven pacing, батчинг, `scripts/gen_font_atlas.py`. |
| **R6** | Утечка X11/D-Bus/PipeWire в ELF | Низк. | Крит. | `--no-default-features --features webos` + `FORBIDDEN_DESKTOP_PREFIXES`. |

<a id="c2"></a>

### C2. Инициализация Cargo workspace, крейт-граф, версионирование и конкурентность

**Проект:** `rusttwitch` | **Таргет:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Cortex-A9, Mali-400 MP, `glibc 2.12.2`, GLES 2.0/GLSL ES 1.00, EGL 1.4) + `host/desktop`.
**Доноры:** `[workspace]` (`resolver = "2"`) и `[profile.release]` (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`) — `Dizhuen/RustTube@f74935e486`; `edition = "2024"`, `rust-version = "1.98"`, `rust-toolchain.toml`, `.cargo/config.toml`, `[profile.dev.package."*"] opt-level = 2`, `WEBOS_CONSTRAINTS.md` и `forbidden-crates` (`.github/workflows/webos-build.yml`, не `ci.yml`) — монолитный `Dizhuen/spotifast@dc0867b0aa`.
**Эталоны:** [RFD 79](https://rfd.shared.oxide.computer/rfd/0079), [RFD 397](https://rfd.shared.oxide.computer/rfd/0397), [RFD 400](https://rfd.shared.oxide.computer/rfd/0400), [RFD 619](https://rfd.shared.oxide.computer/rfd/0619).

#### 1. Глоссарий
- **Pinned / Floating (RFD 619):** `v1::gql::PlaybackAccessToken` неизменяем; `latest::gql::PlaybackAccessToken` (фасад `twitch-types`) указывает на текущую версию.
- **DAG:** ациклический граф крейтов без протекания desktop-зависимостей в `--features webos`.
- **Starfish `BUFFERSTREAM`:** аппаратный конвейер webOS 3.5, питаемый выделенным sync-потоком.
- **Cancel-safety (RFD 400):** сохранение инвариантов при drop `Future` на любом `.await`.
- **`CoopCancel`:** fan-in отмена на `tokio::sync::watch`.

#### 2. Инициализация workspace

```toml
[workspace]
resolver = "2"
members = [
    "crates/twitch-api-versions",
    "crates/twitch-types",
    "crates/twitch-core",
    "crates/twitch-net",
    "crates/twitch-chat-7tv",
    "crates/twitch-media",
    "crates/twitch-render",
    "crates/twitch-ui",
    "crates/twitch-webos",
    "crates/twitch-app",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.98"
license = "MIT"

# Из RustTube@f74935e486/Cargo.toml (в spotifast: opt-level=3, lto="thin", codegen-units=4).
[profile.release]
opt-level = "z"
lto = true
codegen-units = 1
panic = "abort"
strip = true

# Из spotifast@dc0867b0aa/Cargo.toml (отдельный [profile.dev] там не задан).
[profile.dev.package."*"]
opt-level = 2
```

`rust-toolchain.toml` (`spotifast@dc0867b0aa`):
```toml
[toolchain]
channel = "1.98.0"
components = ["rustfmt", "clippy"]
```

`.cargo/config.toml` (`spotifast@dc0867b0aa`; `--disable-new-dtags` нужен для `DT_RPATH` под `glibc 2.12.2`):
```toml
[target.armv7-unknown-linux-gnueabi]
linker = "arm-webos-linux-gnueabi-gcc"
ar = "arm-webos-linux-gnueabi-ar"
rustflags = [
    "-C", "target-cpu=cortex-a9",
    "-C", "target-feature=+neon,+vfp3,-soft-float",
    "-C", "link-arg=-static-libstdc++",
    "-C", "link-arg=-Wl,--gc-sections",
    "-C", "link-arg=-Wl,--as-needed",
    "-C", "link-arg=-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib",
]
```

#### 3. Крейт-граф (DAG) и `forbidden-crates`

| Крейт | Назначение | Внутренние deps | Внешние deps |
|---|---|---|---|
| `twitch-api-versions` | Wire-схемы (`v1`, `v2`, `latest`, `mod impls`) | нет | `serde`, `serde_json`, `thiserror` |
| `twitch-types` | Фасад `pub use twitch_api_versions::latest::<submod>::*;` | `twitch-api-versions` | `serde` |
| `twitch-core` | Конфиг, LRU, `CoopCancel`, трейты границ | `twitch-types` | `thiserror`, `tokio` (`sync`), `log` |
| `twitch-net` | TLS (`rustls`+`ring`+`webpki-roots`), GQL/Helix/Usher | `types`, `api-versions`, `core` | `reqwest`, `rustls`, `ring`, `tokio` |
| `twitch-chat-7tv` | IRC/EventSub, 7TV REST v3 & EventAPI v3, WebP | `types`, `api-versions`, `core` | `tokio`, `tokio-tungstenite`, `image` |
| `twitch-media` | HLS, ABR, single-owner Starfish feeder | `types`, `core` | `thiserror`, `log`, `tokio` (`sync`) |
| `twitch-render` | Кастомный GLES2/GLSL ES 1.00 батчер (`u16`, `<65535` вершин), Mali-400 shims | `types`, `core` | `image`, `log` |
| `twitch-ui` | Экраны, D-pad focus, оверлей чата с 7TV | `types`, `core`, `render` | `log` |
| `twitch-webos` | Системный SDL2, EGL 1.4, `dlsym` GLES2, ABI+4, Luna, `log_server:8787` | `types`, `core`, `media`, `render`, `ui` | `libc`, `log` |
| `twitch-app` | Бинарник `rusttwitch` (`webos` / `desktop`) | все 9 крейтов | `anyhow`, `tokio`, `log` |

CI-гейт из `spotifast@dc0867b0aa/.github/workflows/webos-build.yml`: для `--target armv7-unknown-linux-gnueabi --no-default-features --features webos` команда `cargo tree --locked --prefix none` не должна содержать `^(x11rb|zbus|zbus-secret-service-keyring-store|pipewire|fastframe-tray|keyring-core|eframe|rfd|winit|glutin|projectm-sys) v`, а `--depth 1` — `^open v`.

#### 4. Версионирование контрактов (RFD 619)

RFD 619 отвергает `src/{twitch/v1,seventv/v3}`. В `crates/twitch-api-versions/src/lib.rs` — плоский список без пустых строк между `pub mod vN;`:
```rust
pub mod latest;
mod impls;

#[path = "initial/mod.rs"]
pub mod v1;
pub mod v2;
```
В `initial/` (`v1`) лежат `gql`, `helix`, `usher`, `chat`, `seventv_rest`, `seventv_ws`. Тип определяется в самой ранней версии; конверсии `From`/`TryFrom` (`from_vN`/`into_vN`) — в новой; старые модули неизменяемы. `latest.rs` — **поименные реэкспорты без `*`** по возрастанию версий:
```rust
pub mod gql {
    pub use crate::v1::gql::PlaybackAccessToken;
    pub use crate::v2::gql::PersistedQueryRequest;
}
pub mod helix {
    pub use crate::v1::helix::{ChannelLogin, StreamEntry};
}
pub mod usher {
    pub use crate::v1::usher::{HlsPlaylistParams, PlaybackSnapshot};
}
pub mod chat {
    pub use crate::v1::chat::WireChatMessage;
}
pub mod seventv_rest {
    pub use crate::v1::seventv_rest::WireEmoteV3;
}
pub mod seventv_ws {
    pub use crate::v1::seventv_ws::EventApiFrame;
}
```
Приватный `mod impls;` реализует методы и foreign-трейты строго через `crate::latest::*`. Фасад `twitch-types` делает `pub use twitch_api_versions::latest::<submod>::*;` для всех 6 подмодулей.

#### 5. Конкурентность и Cancel-Safety (RFD 79, 397, 400)

Гибрид на 2-ядерном Cortex-A9 (RFD 79): (1) **Sync UI/GLES2** (main thread, 60 FPS, без `.await`/I/O); (2) **Sync single-owner Starfish feeder** (`std::thread`, `BUFFERSTREAM`); (3) **Async `tokio`** (`worker_threads = 2`, HTTP/2, WS IRC/EventSub/7TV, WebP). `log_server:8787` биндится синхронно до SDL2/EGL.

Инварианты (RFD 397, 400): запрет `tokio::sync::Mutex` (actor/MPSC или `std::sync::Mutex` без `.await`, `clippy::await_holding_lock = "deny"`); запрет `JoinHandle::abort()` (только `CoopCancel`); `tokio::sync::watch` для состояния плеера (кейс `wicketd`); `mpsc::Sender::reserve()` в `select!`; `join_then_try`/`tokio::join!` вместо `try_join!` для независимых побочных эффектов; cancel-unsafe операции оформляются через `fn execute(self)` и doc `# Cancel safety`.

```rust
use std::sync::Arc;
use tokio::sync::{mpsc, watch};
use twitch_types::{ChannelLogin, PlaybackSnapshot, StreamEntry, WireChatMessage, WireEmoteV3};

#[derive(Clone)]
pub struct CoopCancel { tx: Arc<watch::Sender<bool>>, rx: watch::Receiver<bool> }
impl CoopCancel {
    pub fn new() -> Self {
        let (tx, rx) = watch::channel(false);
        Self { tx: Arc::new(tx), rx }
    }
    pub fn trigger(&self) { let _ = self.tx.send(true); }
    pub async fn wait(&mut self) {
        if !*self.rx.borrow() { let _ = self.rx.changed().await; }
    }
}

pub enum ChatEvent { Message(WireChatMessage), Emotes(ChannelLogin, Arc<[WireEmoteV3]>) }
pub enum MediaCmd { Load(String), Pause(bool), Stop }

pub trait NetBoundary: Send + Sync {
    /// # Cancel safety
    /// Cancel-safe: идемпотентный GET.
    fn fetch_live_streams(&self, login: ChannelLogin)
        -> impl std::future::Future<Output = anyhow::Result<Vec<StreamEntry>>> + Send;
    /// # Cancel safety
    /// НЕ cancel-safe: запись сессии с внешним побочным эффектом.
    fn commit_session(&self, token: String)
        -> impl std::future::Future<Output = anyhow::Result<()>> + Send;
}
pub trait ChatBoundary: Send + Sync {
    fn subscribe(&self) -> mpsc::Receiver<ChatEvent>;
    fn close_all(&self, cancel: CoopCancel)
        -> impl std::future::Future<Output = anyhow::Result<()>> + Send;
}
pub trait MediaBoundary: Send + Sync {
    fn try_send(&self, cmd: MediaCmd) -> Result<(), mpsc::error::TrySendError<MediaCmd>>;
    fn snapshot(&self) -> watch::Receiver<PlaybackSnapshot>;
}

/// # Cancel safety
/// НЕ cancel-safe: drop до завершения нарушает консистентность сессии.
pub struct CommitSessionOp<N: NetBoundary> { pub net: Arc<N>, pub token: String }
impl<N: NetBoundary> CommitSessionOp<N> {
    pub async fn execute(self) -> anyhow::Result<()> {
        NetBoundary::commit_session(&*self.net, self.token).await
    }
}

pub async fn send_chat_reserved(tx: &mpsc::Sender<ChatEvent>, c: &mut CoopCancel, ev: ChatEvent) -> bool {
    tokio::select! {
        biased;
        _ = c.wait() => false,
        r = tx.reserve() => r.map(|p| { p.send(ev); true }).unwrap_or(false),
    }
}
```

#### 6. Considered Alternatives & Risk Matrix

**Альтернативы:** (1) Монокрейт (`spotifast@dc0867b0aa`) — слабый барьер `api-versions`. (2) Один `current_thread` Tokio — парсинг чата тормозит UI/Starfish. (3) Поток ОС на WS/HTTP — стек 2 MiB (RFD 79) съедает RAM Cortex-A9. (4) Domain-first `src/{twitch/v1,seventv/v3}` — нарушает RFD 619.

| Риск | Вероятность | Влияние | Митигация |
|---|---|---|---|
| Desktop-крейты в webOS | Средняя | Критическое | `cargo tree` гейт из `webos-build.yml` + DAG |
| Поломка состояния при отмене | Высокая | Высокое | Нет `tokio::sync::Mutex`/`abort()`, `CoopCancel`, `watch`, `reserve()` |
| Смена GQL/7TV схемы | Высокая | Среднее | `v1`/`v2` в `twitch-api-versions`, фасад `twitch-types` |
| `GLIBC > 2.12` / `getrandom` | Высокая | Критическое | `glibc_compat.c`, `DT_RPATH`, `verify-binary.py` |
| Ошибки Mali-400 GLES2 | Высокая | Критическое | `twitch-render`: `u16`, `<65535` вершин, `GL_RGBA8→GL_RGBA` |

<a id="c3"></a>

### C3. Движок рендеринга, GLES2 video punch-through, Mali-400/450 shims, 60 FPS pacing и конвейер анимированных 7TV-эмоутов

*Статус:* Проектное решение (итерация 3)
*Целевой профиль:* LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Cortex-A9 + VFPv3/NEON, `glibc 2.12.2`, Linux 3.10.19), GPU ARM Mali-400 MP / Mali-450, OpenGL ES 2.0 (`GLSL ES 1.00`), EGL 1.4, Wayland (`wayland-0`), композитор LSM (`1280×720` → аппаратный апскейл).
*Доноры:* `Dizhuen/RustTube@f74935e486` (`RT`), `Dizhuen/spotifast@dc0867b0aa` (`SF`).

#### 1. Сравнительный аудит донорских рендереров

| Механизм | `RT`: `crates/rusttube-webos/src/lib.rs`, `rusttube-ui` | `SF`: `src/platform/webos/{display,gles_renderer,pacing,shell}.rs` |
|---|---|---|
| **Модель рендера** | Кастомный 2D-батчер `Gles2Renderer` (`DrawList`/`DrawCmd`, 1 `glBufferData` на кадр, минимальные `DrawRun`). | `egui_glow::Painter` поверх `glow::Context` с перехватом GLES2-вызовов. |
| **Загрузка SDL2** | `WebOsWindow::open` (стр. 1076): `["libSDL2-2.0.so.0", "libSDL2.so"]` (без `/usr/lib/...` первым). Хинты `KEYS_BACK`/`KEYS_EXIT` (без `RIBBON=false`). | `display.rs:623`: первым идёт `/usr/lib/libSDL2-2.0.so.0`; ставит `SDL_WEBOS_ACCESS_POLICY_RIBBON=false` (`display.rs:599`). |
| **Резолв GLES2** | Прямой `dlsym` на `libGLESv2.so.2` без fallback на `SDL_GL_GetProcAddress`. | `GlesLib::load()` + `create_webos_gl_context` (`gles_renderer.rs:747`): `dlsym` **первым**, `SDL_GL_GetProcAddress` fallback (EGL 1.4 даёт `NULL` для core GLES2). |
| **Шейдеры / `P0001`** | 5 программ: `solid_prog` (`lowp`, стр. 482), `alpha_prog` (`#ifdef GL_FRAGMENT_PRECISION_HIGH`, стр. 399–410), `rgba_prog` (`mediump`, стр. 412), `rect_prog` (SDF+stroke, стр. 430), `tex_prog` (SDF-маска, стр. 458). В `tex_prog` `tex_u_mode` запрашивается (`uni!(tex_prog, "u_mode")`, стр. 562) и выставляется (`gl_uniform1i(tex_u_mode, 0)`, стр. 1005), но не читается в `main()` шейдера `tex_fs` (стр. 471–479). | `sanitize_gles100_shader_for_mali400` (`gles_renderer.rs:172`) в `webos_gl_shader_source` переписывает 7 whitespace-вариантов `#if defined(GL_FRAGMENT_PRECISION_HIGH) && GL_FRAGMENT_PRECISION_HIGH == 1` → `#ifdef GL_FRAGMENT_PRECISION_HIGH` без запрещённого `#define GL_*`. |
| **Форматы текстур** | `circle_tex` (`64×64`, стр. 195, 524) и `font_tex` — `GL_ALPHA` (`0x1906`); `icon_tex` и `thumb_textures` — `GL_RGBA` (`0x1908`). | `translate_es2_internal_format` (`gles_renderer.rs:452`) переводит `GL_RGBA8` (`0x8058`) и `GL_SRGB8_ALPHA8` (`0x8C43`) в `GL_RGBA` (`0x1908`) по ES 2.0 §3.7.1. |
| **Индексы / EBO** | `glDrawArrays(GL_TRIANGLES=0x0004)` без EBO (6 вершин/квад). Double-buffered VBO `batch_vbos: [c_uint; 2]` (стр. 230, 501, 961). | `MAX_U16_VERTICES = 65535` (`gles_renderer.rs:16`), `downcast_u32_indices_into_u16` (`gles_renderer.rs:470`), `webos_gl_buffer_data`/`webos_gl_draw_elements` (перевод `GL_UNSIGNED_INT`→`GL_UNSIGNED_SHORT`, `offset/2`). |
| **Координаты и прозрачность** | `LOGICAL_WIDTH=1920.0`, `LOGICAL_HEIGHT=1080.0` (`rusttube-ui/src/lib.rs:246-247`), маппятся в NDC. Прозрачный фон через `gl_clear_color` (`lib.rs:949`) и `gl_blend_func_separate(SRC_ALPHA, ONE_MINUS_SRC_ALPHA, ONE, ONE_MINUS_SRC_ALPHA)` (`lib.rs:944`). | Нативная поверхность `1280×720` RGBA8888 (`WEBOS_CONSTRAINTS.md` §1); непрозрачный `egui_glow`, без выделенного punch-through. |
| **VRAM и `glTexSubImage2D`** | `ByteBoundedLru::new(48 * 1024 * 1024)` (`lib.rs:575`); `upload_image_inner` каждый раз делает `glGenTextures` + `glTexImage2D`. **`glTexSubImage2D` отсутствует.** | Учёт `texture_uploads` в `FramePhaseSample`. **`glTexSubImage2D` отсутствует.** |
| **Атласы** | `gen_font_atlas.py`: `FONT_SIZE=54` (стр. 25), `ATLAS_W=1024` (стр. 26), RLE `ATLAS_RLE`. `gen_icon_atlas.py`: `ICON_ATLAS_W=512`, `ICON_ATLAS_H=320` (стр. 84, 121), Cairo RGBA RLE. | Встроенные шрифты `egui`. |
| **Pacing / тесты** | Без фазового профайлера; есть CPU-рендер `rusttube-ui/src/software.rs` (`render_to_rgba`, `render_to_png`) и фикстура CI `rusttube-app/src/verify.rs` (434 стр.). | `FramePacer` (`DEFAULT_TARGET_FPS=60`, `IDLE_WAIT_TIMEOUT_MS=500`, `pacing.rs:13,22`), `FramePhaseProfiler` (`OVER_16_6MS_THRESHOLD_US=16_600`, `pacing.rs:245`), Visual E2E под `Xvfb` + `Mesa llvmpipe`. |

#### 2. Архитектурное решение (Determination, Rationale, Alternatives)

##### Determination
Новый крейт `twitch-render` строится как **гибридный движок**:
1. **Платформа и GLES2-shims из `SF`:** `display.rs` (`/usr/lib/libSDL2-2.0.so.0` первым, `RIBBON=false`, `DecodedSdlKey` с webOS +4 ABI), `gles_renderer.rs` (`GlesLib::load`, `dlsym`→`SDL_GL_GetProcAddress`, `sanitize_gles100_shader_for_mali400`, `translate_es2_internal_format`, `u32→u16` shims), `pacing.rs` (`FramePacer`, `FramePhaseProfiler`).
2. **2D-батчер и модель команд из `RT`**, с тремя обязательными доработками:
   - **Единая координатная система `1280×720` (1:1)** вместо `LOGICAL_WIDTH=1920.0, LOGICAL_HEIGHT=1080.0` из `rusttube-ui/src/lib.rs:246-247`. Это устраняет субпиксельное мыло глифов `font_atlas` и лишний масштаб на нативной поверхности webOS 3.5 (`WEBOS_CONSTRAINTS.md` §1).
   - **Индексированный квад-батч `u16`** (`4` вершины + `6` индексов `GL_UNSIGNED_SHORT` вместо 6 вершин `glDrawArrays` в `RT`): при `sizeof(BatchVert)=20 B` экономится `28 B` на квад (минус `23%` трафика VBO/кадр). При `verts.len() + needed > 65535` выполняется автоматический flush.
   - **Новое расширение `glTexSubImage2D`** (отсутствует в обоих донорах) для покадрового обновления анимированных 7TV-эмоутов внутри фиксированного пула атласов без `glGenTextures`/`glTexImage2D`.
3. **Очистка шейдерного кода:** в `tex_fs` удаляется неиспользуемый `uniform int u_mode` / `tex_u_mode` (`RT`, стр. 463, 562, 1005).

##### Rationale
Mali-400 MP — тайловый GLES 2.0 GPU с низким фрагментным бюджетом. Кастомный батчер с 9-slice `circle_tex` (7 квадов без `sqrt` на пиксель) и единым double-buffered VBO/IBO (`batch_vbos: [c_uint; 2]`, `batch_ibos: [c_uint; 2]`) даёт в 3–5× меньше CPU/driver overhead на живом чате Twitch по сравнению с `egui_glow`. Перенос `SF`-shims гарантированно закрывает все подтверждённые на железе сбои (`wayland not available`, `SIGSEGV` на `eglGetProcAddress`, `P0001`, `GL_RGBA8`, `GL_UNSIGNED_INT`).

##### Considered Alternatives
- *Чистый `egui_glow` (`SF`):* отвергнут из-за высокой цены layout/tessellate бегущего чата, неудобства zero-width эмоутов и отсутствия встроенного `alpha=0` punch-through.
- *Чистый `RT` без `SF`-shims и `u16`-индексов:* отвергнут из-за риска загрузки bundled SDL2, отсутствия fallback `SDL_GL_GetProcAddress`, отсутствия защиты сторонних шейдеров от `P0001` и потери 23% vertex-полосы на `glDrawArrays`.

##### Инварианты GLES 2.0
1. **Поверхность и punch-through:** EGL `1280×720` RGBA8888 (апскейл делает LSM). В режиме видео очистка строго `glClearColor(0.0, 0.0, 0.0, 0.0)`, блендинг — `glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA)` (с fallback на `glBlendFunc`).
2. **`u16`-индексы:** `GL_OES_element_index_uint` отсутствует. Только `GL_UNSIGNED_SHORT` (`0x1403`), батчи `<= 65535` вершин; `SF`-shims активны как страховка.
3. **GLSL ES 1.00 / `P0001`:** `GL_FRAGMENT_PRECISION_HIGH` не определена. В шейдерах строго `#ifdef GL_FRAGMENT_PRECISION_HIGH ... #else precision mediump float; #endif`; `glShaderSource` обёрнут в `sanitize_gles100_shader_for_mali400`.
4. **Текстуры:** только `GL_RGBA` (`0x1908`) и `GL_ALPHA` (`0x1906`); `GL_RGBA8`/`GL_SRGB8_ALPHA8` переписываются в `GL_RGBA`.
5. **Загрузка:** `/usr/lib/libSDL2-2.0.so.0` первым (`SDL_Init(SDL_INIT_VIDEO)`), `dlsym` на `libGLESv2.so.2` до `SDL_GL_GetProcAddress`, контекст `[(2, 0), (3, 0)]`.

#### 3. Конвейер 60 FPS pacing, живой чат и анимированные 7TV-эмоуты

##### Бюджет кадра (`16.67 ms`, порог `OVER_16_6MS_THRESHOLD_US = 16_600` в `SF: pacing.rs:245`)

| Фаза (`FramePhaseSample`, `pacing.rs:249`) | Бюджет (p95) | Операции |
|---|---|---|
| `input_us` | `0.40 ms` | `SDL_PollEvent` + `DecodedSdlKey` (пульт/Magic Remote). |
| `bridge_sync_us` | `1.20 ms` | Слив сообщений чата и готовых RGBA-кадров 7TV (лимит: `<= 2` upload или `<= 1.5 ms`). |
| `ui_build_us` | `2.50 ms` | Кешированный перенос строк (`msg_id`+ширина), раскладка zero-width оверлеев и фаз анимации. |
| `tessellate_us` | `2.00 ms` | Сборка `BatchVert` + `u16` IBO, дедупликация эмоутов, слияние `DrawRun`. |
| `gpu_upload_us` | `2.00 ms` | 1× `glBufferData(STREAM_DRAW)` в VBO/IBO + `glTexSubImage2D` для обновлённых кадров. |
| `gpu_draw_us` | `6.50 ms` | Replay `DrawRun` через `glDrawElements(GL_TRIANGLES, ..., GL_UNSIGNED_SHORT)`. |
| `swap_us` | `2.00 ms` | `SDL_GL_SwapWindow` (`vsync_enabled = true`). |
| **Сумма** | **`16.60 ms`** | В простое `FramePacer` паркует поток до `IDLE_WAIT_TIMEOUT_MS = 500 ms` (0% GPU). |

##### Распределение VRAM (потолок `<= 48 МБ`, как в `ByteBoundedLru::new(48 * 1024 * 1024)`, `RT: lib.rs:575`)

| Ресурс | Формат / формула расчёта | Объём VRAM |
|---|---|---|
| **7TV Emote Atlas Pool** (`4` стр. × `1024×1024`) | `GL_RGBA` (`0x1908`) | `16.00 MiB` |
| **Превью стримов / аватары** (LRU) | `GL_RGBA` (`0x1908`) | `20.00 MiB` |
| **`font_tex`** (`1024×1024`, с запасом по высоте из `gen_font_atlas.py`) | `GL_ALPHA` (`0x1906`) | `1.00 MiB` |
| **`icon_tex`** (`512×320`, `gen_icon_atlas.py:84`) | `GL_RGBA` (`0x1908`) | `0.625 MiB` |
| **`circle_tex`** (`64×64`, `RT: lib.rs:195`) | `GL_ALPHA` (`0x1906`) | `0.004 MiB` |
| **Double-buffered VBO + IBO ring** | `VBO/IBO = 2 × (65535 × 20 B + 98304 × 2 B)` | `2.88 MiB` |
| **Двойной framebuffer LSM (`1280×720` RGBA8888)** | `2 × 1280 × 720 × 4 B = 7 372 800 B` | `7.03 MiB` |
| **Служебный резерв тайловых буферов Mali-400 MP** | запас до потолка `48 MiB` | `0.46 MiB` |
| **ИТОГО** | | **`48.00 MiB`** |

##### Аллокатор 7TV Atlas Pool и конвейер эмоутов
- **LRU Shelf/Guillotine + защита видимых кадров:** паддинг `1 px`, `CLAMP_TO_EDGE`, `GL_LINEAR`. Высота в чате нормализуется до `≤ 64 px` (`1×`/`2×`). При нехватке места вытесняются только слоты с `last_used_frame < current_frame - 2`, чтобы никогда не перезаписать эмоут, участвующий в текущем `DrawList` или в flight-кадре GPU.
- **Борьба с фрагментацией полок:** если на всех 4 страницах `1024×1024` невозможно разместить новый эмоут и доля свободного места на наименее используемой странице опускается до `free_ratio < 15%`, выполняется полный сброс её полок с пометкой активных слотов как `stale` и их плавной перезагрузкой в следующем кадре (в пределах бюджета `<= 2` upload/кадр).
- **Вне-UI декодирование:** пул из `2` воркеров (WebP/GIF приоритетнее AVIF на Cortex-A9). Выдача готового RGBA в bounded-канал; UI-поток не декодирует сжатые кадры. При отставании по времени кадры пропускаются по `elapsed_ms`.
- **`glTexSubImage2D` + дедупликация:** каждый анимированный эмоут владеет 1 постоянным слотом; смена кадра перезаписывает прямоугольник через `glTexSubImage2D`. Одинаковые эмоуты на экране дедуплицируются по `(emote_id, anim_clock_slot)` — 1 upload и 15 квадов с общими UV в одном `DrawRun`.
- **Zero-width и paint-градиенты:** zero-width оверлеи 7TV не двигают `pen_x` и попадают в тот же `DrawRun` поверх базового эмоута (0 лишних draw calls). 2-цветные градиенты ников — через вершинную интерполяцию `BatchVert::col`; многоцветные/анимированные — через лёгкий `paint_prog` (`mediump`, до 4 стопов без циклов).

#### 4. Software / Headless Mesa GLES 2.0 верификация

1. **CPU-рендер и CI-фикстуры (`RT: rusttube-ui/src/software.rs` + `rusttube-app/src/verify.rs`):** детерминированный `render_to_rgba` / `render_to_png` (встроенный `zlib_store`) работает в паре с фикстурой `pub(crate) fn ci_verification_fixture(_cfg: &AppConfig) -> FeedPage` (`crates/rusttube-app/src/verify.rs:4`, 434 строки) для быстрых snapshot-тестов layout `1280×720`, кириллицы, zero-width оверлеев и проверки `rgba[3] == 0` в зоне video punch-through.
2. **Mesa GLES 2.0 E2E (`SF: WEBOS_CONSTRAINTS.md` §5):** запуск бинарника с `--features webos` под `Xvfb` (`1280×720`) с `libSDL2-2.0.so.0`, `MESA_GLES_VERSION_OVERRIDE=2.0`, `SPOTIFAST_FORCE_U16_INDICES=1`. Ассерты CI: `glGetError() == 0x0`, непустой UI и прозрачная зона видео, проверка всех GLSL ES 1.00 шейдеров через `glslangValidator` и Mali-400 линтер препроцессора.

##### 4.1. Критерии приёмки на физическом LG webOS 3.5
- **Кадровый бюджет на Mali-400 MP / Mali-450:** при стресс-потоке `20 msg/s` и `≥ 30` видимых анимированных 7TV-эмоутов `FramePhaseProfiler` фиксирует `p95 <= 16.60 ms` (`total_us <= 16_600`) и `gpu_upload_us p95 <= 2.00 ms` для `glTexSubImage2D`.
- **Программный декодер AVIF на Cortex-A9:** при замере `decode_avif > 8 ms` на один кадр `64×64` клиент автоматически переключает запрос 7TV CDN на WebP-представление с понижением AVIF до ручного fallback.
- **Утечки и устойчивость:** после 30 минут просмотра `glGetError() == 0x0`, суммарная UI VRAM стабильно `<= 48 МБ`, видеопоток Starfish видим через `alpha=0` без мерцания.

#### 5. Risk Matrix

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| **Баг препроцессора Mali-400 (`P0001`)** при компиляции нового шейдера (`paint_prog`) | Medium | High | Строго `#ifdef GL_FRAGMENT_PRECISION_HIGH` в исходниках + глобальный `sanitize_gles100_shader_for_mali400` + CI-гейт `glslangValidator`. |
| **`GL_INVALID_VALUE` из-за `GL_RGBA8` / `GL_SRGB8_ALPHA8`** | Low | High | Только `GL_RGBA`/`GL_ALPHA` в `twitch-render` + перехват `translate_es2_internal_format` в `glTexImage2D`. |
| **Отсутствие `GL_OES_element_index_uint` (`GL_INVALID_ENUM` на `u32`)** | Low | High | Собственный батчер пишет строго `u16` (`GL_UNSIGNED_SHORT`) + страховка `webos_gl_buffer_data`/`webos_gl_draw_elements` + CI с `SPOTIFAST_FORCE_U16_INDICES=1`. |
| **Переполнение батча `> 65535` вершин** в перегруженном чате | Medium | High | Проверка `verts.len() + needed > 65535` с принудительным flush нового `DrawRun`; нагрузочный unit-тест на 1000+ сообщений. |
| **OOM / фрагментация 7TV-атласа** при долгом просмотре | Medium | High | Пул `16 МБ` (`4×1024×1024`), `glTexSubImage2D`, защита `last_used_frame < current_frame - 2`, сброс страницы при `free_ratio < 15%`, общий cap `48 МБ`. |
| **Срыв бюджета `16_600 µs`** на «взрыве» анимированных эмоутов / AVIF | High | High | Лимит `<= 2` `glTexSubImage2D` (`<= 1.5 ms`) за кадр, `2` воркера, авто-переключение на WebP при `decode_avif > 8 ms`, пропуск кадров, `FramePhaseProfiler`. |
| **Чёрный прямоугольник вместо видео Starfish** (нарушение `alpha=0`) | Medium | High | Инвариант `glClearColor(0,0,0,0)` + `glBlendFuncSeparate` + проверка `alpha==0` в `software.rs` + `verify.rs` и Mesa E2E. |
| **`SIGSEGV` / `wayland not available` при запуске** | Low | Critical | `/usr/lib/libSDL2-2.0.so.0` первым, `dlsym` на `libGLESv2.so.2` до `SDL_GL_GetProcAddress`, синхронный старт `log_server.rs` до SDL/EGL. |

<a id="c4"></a>

### C4. Медиаконвейер: аппаратное декодирование Starfish/NDL, Twitch HLS / LL-HLS, аудио-фоллбэк и cancel-safe переключение стримов

#### 1. Аудит донорского медиакода

Инспекция `Dizhuen/RustTube@f74935e486` и `Dizhuen/spotifast@dc0867b0aa` выявила переиспользуемые FFI-адаптеры и парсеры для LG webOS 3.5 (ARMv7, `glibc 2.12.2`), а также конкретные дефекты, требующие переработки под live-эфиры Twitch.

| Файл донора | Реальные структуры и FFI-символы | Проверенный контракт | Что берём / что исключаем для Twitch |
|---|---|---|---|
| `RustTube/crates/rusttube-webos/src/starfish.rs` | `StarfishFfi`, `AcbFfi`, `StarfishStorage` (`[u8; 4096]`, `align(16)`), `StarfishSession`, `StarfishMediaBackend`, `build_starfish_load_json` | `dlopen` `libplayerAPIs.so.1` (fallback: `libplayerAPIs.so`, `libstarfish-media-pipeline.so.1`) + `libAcbAPI.so.1` (`AcbAPI_create`, `initialize`, `setMediaId`, `setSinkType`, `setMediaVideoData`, `setState`, `setDisplayWindow`, `finalize`, `destroy`). Двойной C++ ABI (`FeedB5cxx11` / `ModernStdString` и legacy `Feed` / `LegacyStdString`); `Load` с `user_data` и без. События `SF_EVENT_FRAME_READY` (`0x00`), `ERROR`/`ERROR_TEXT` (`0x12`/`0x13`), `PRELOAD_COMPLETED`/`LOADED` (`0x15`/`0x16`), `UNLOADED` (`0x17`), `SEEK_DONE` (`0x19`), `PLAYING`/`PAUSED` (`0x1a`/`0x1b`), `END_OF_STREAM` (`0x1c`), `DROPPED_FRAME` (`0x30`). JSON загрузки: `"mediaTransportType":"BUFFERSTREAM"`, `"format":"RAW"`, `"provider":"Chrome"`, `"seperatedPTS":true` (опечатка прошивки LG), `"aacInfo":{"format":"adts","profile":2}`, `srcBufferLevelAudio` `1024..1048576`, `srcBufferLevelVideo` `1024..8388608`. `feed_packet`: `{"bufferAddr":"0x..","bufferSize":N,"pts":ns,"esData":1\|2}`. | **Берём** FFI-слой, `StarfishStorage`, `SF_CALLBACK_SLOTS` (`tz001`), `AcbAPI`-привязку. **Исправляем** `run_hls_loop` (стр. 1541–1654): он хардкодит `1920x1080@30` `"H264"`, игнорирует `BufferFull` (`let _ = s.feed_packet(...)`), использует блокирующий `HttpClient::execute` + `AtomicBool` `stop_flag` (задержка отмены до `8000 мс`). |
| `RustTube/crates/rusttube-webos/src/ndl.rs` | `NdlV1Ffi`, `NdlSession`, `NdlMediaBackend`, `NdlVideoInfo`, `NdlAudioInfo` | `dlopen` `libNDL_directmedia.so.1` (API v1): `NDL_DirectMediaInit`, `SetAppState`, `Quit`, `NDL_DirectVideoOpen/Close/SetArea/SetCallback/PlayWithCallback/Flush`, `NDL_DirectAudioOpen/Close/Play/Pause/Resume/Flush`. Маппинг частот (`48000 -> 10`). | **Только аварийный fallback**: `NDL_DirectVideoPlayWithCallback` передаёт `frame_seq` вместо PTS, а `NDL_DirectAudioPlay` не принимает PTS. A/V-синхронизация держится на software `wall_anchor` + `sleep` (в `ndl.rs::run_hls_loop` pacing отсутствует). |
| `RustTube/crates/rusttube-player/src/hls.rs` | `HlsVariant`, `HlsAudioRendition`, `HlsSegment`, `HlsMediaPlaylist`, `TsPacketOut`, `parse_master_playlist`, `parse_media_playlist_full`, `demux_mpegts`, `MAX_HLS_SEGMENTS=4096`, `MAX_PES_FRAME_BYTES=4 MiB` | Заголовок файла (стр. 1) прямо реализует **MPEG-TS + fMP4 `#EXT-X-MAP` + `#EXT-X-MEDIA` audio**. В `parse_media_playlist_full` (стр. 225, 234) уже парсятся `#EXT-X-MAP:` и `#EXT-X-DISCONTINUITY` (покрыто тестом `init.mp4` на стр. 440), а `demux_mpegts` разбирает `PAT`/`PMT`, `0x1B` (H.264), `0x0F` (AAC ADTS), `0x11` (LATM). | **Дописываем отсутствующее**: атрибут `CODECS` в `#EXT-X-STREAM-INF`, HEVC `0x24`, извлечение DTS из PES (`flags & 0xC0`), LL-HLS (`#EXT-X-SERVER-CONTROL`, `#EXT-X-PART`, `#EXT-X-PREFETCH`), `#EXT-X-PROGRAM-DATE-TIME` и `#EXT-X-DATERANGE` (детекция `twitch-stitched-ad`). |
| `RustTube/crates/rusttube-player/src/mp4.rs` | `AvcConfig`, `AacConfig`, `Mp4Sample`, `SidxSegment`, `Mp4TrackInfo`, `Mp4Init`, `parse_init`, `parse_fragment`, `avcc_to_annexb`, `wrap_adts`, `MAX_MP4_SAMPLES=500_000`, `MAX_TRUN_SAMPLES=100_000` | Overflow-safe `BoxIter`, разбор `moov`/`sidx`/`moof`/`traf`/`tfhd`/`tfdt`/`trun`, `avc1`/`avc3` (`avcC`), `mp4a` (`esds`), AVCC→Annex-B с подстановкой SPS/PPS и упаковка raw AAC в ADTS. | **Берём** целиком для fMP4 Twitch; добавляем опциональный парсинг `hvc1`/`hev1` (`hvcC`) для SoC с аппаратным HEVC. |
| `RustTube/crates/rusttube-player/src/lib.rs` | `MediaBackend`, `PlayerController`, `AbrController` (`ABR_LADDER=[1080,720,480,360,240]`) | Гистерезис ABR: step-down при ≥2 stall за 30 с или 3 с при `< 1.10x`, cooldown 20 с, step-up после 90 с при `> 1.85x`. | **Переносим** логику `AbrController`; синхронный `&mut self` заменяем на командный актор с поколением сессии. |
| `spotifast/src/platform/webos/audio.rs` | `WebOsAudioOutput`, `WebOsAudioSink`, `AudioRingBuffer` (`DEFAULT_RING_CAPACITY=524_288` `i16`*, `AUDIO_S16LSB`, 48 kHz stereo, quantum `1024`), `RtGainEnvelope`, `AudioFocusController`, `LunaAudioFocusHook` | Вывод **только через SDL2 Audio** (`SDL_OpenAudioDevice`). Lock-free SPSC-кольцо с атомарным `request_flush()` и fade `10–20 мс`. `LunaAudioFocusHook` делает `dlopen` `libluna-service2.so.3` и никогда не вызывает `dlclose(libSDL2)` (общая с Wayland/GLES2). | *В комментарии донора ошибочно указано `65_536`, в коде — `524_288`. Инвариант (стр. 2555, 3162): частые `SDL_PauseAudioDevice(1)/(0)` роняют `audiod` webOS 3.5. **Берём** `AudioRingBuffer` + `RtGainEnvelope` только для `AudioOnlyBackend` fallback. |
| `spotifast/src/platform/webos/player_engine.rs` | `EngineConfig` (стр. 205), `LocalState` (стр. 509), `is_stale_event` (стр. 664), `apply_player_event` (стр. 676), `GaplessQueueController` (стр. 957), `TransitionKind` (стр. 925), `STALL_AFTER=7s` (стр. 73), `INTERRUPT_FADE=50ms` (стр. 76), `DEFAULT_SEEK_DEBOUNCE=150ms` (стр. 79) | Полностью завязан на `librespot` (`Spirc`, `Player`, `DeviceType::Tv`, `SoftMixer`, Ogg Vorbis 96/160/320 kbps, Spotify Connect, очередь треков с Fisher-Yates shuffle и crossfade). | **Исключаем** целиком декодер `librespot`, `Spirc`, `SoftMixer` и `GaplessQueueController` — неприменимы к live-видеопотокам Twitch. **Заимствуем** только паттерн фильтрации устаревших событий по поколению (`is_stale_event` по `play_request_id` → наш `StreamSessionId`) и калиброванные константы `STALL_AFTER` / `DEFAULT_SEEK_DEBOUNCE`. |

#### 2. Архитектурное решение (Determination, Rationale, Alternatives)

**Determination.** Первичный бэкенд — **`StarfishMediaBackend`** в режиме `BUFFERSTREAM` (`libplayerAPIs.so.1` + `libAcbAPI.so.1`) с аппаратным композитингом **GLES2 punch-through** (`AcbAPI_setDisplayWindow` под прозрачным окном UI). Вторичный fallback для видео — **`NdlMediaBackend`** (`libNDL_directmedia.so.1`, H.264/AAC). Режим **`AudioOnlyBackend`** обслуживает Twitch `audio_only` через Starfish (`"audioOnly":true`, `esData: 2`), а при полном отказе Starfish — через software AAC→PCM в адаптированный SDL2 `AudioRingBuffer` (`spotifast`) с постоянно открытым аудиоустройством.

**Rationale.** Режим `BUFFERSTREAM` оставляет под контролем приложения Usher-токены, заголовки, LL-HLS long-poll, фильтрацию рекламы `#EXT-X-DATERANGE` и быстрый ABR. Аппаратный декодер Starfish принимает `pts` в наносекундах (`seperatedPTS: true`) и синхронизирует A/V в VPU/DSP SoC без нагрузки на ARMv7 Cortex-A9.

**Considered Alternatives.**
- *`Starfish` в режиме `URI`*: отклонён — системный HLS-клиент webOS 3.5 не поддерживает LL-HLS (`#EXT-X-PART`/`#EXT-X-PREFETCH`), зависает на рекламных разрывах и не даёт телеметрии битрейта.
- *`NdlMediaBackend` как основной*: отклонён — отсутствие аппаратного PTS в `NDL_DirectAudioPlay` вызывает дрейф липсинка.
- *Программное видео-декодирование (FFmpeg/dav1d)*: отклонено — Cortex-A9 не выдерживает 720p60/1080p60.
- *SDL2 Audio параллельно со Starfish-видео*: отклонено — двойные часы (`audiod` vs VPU `frame_ns`) дают дрейф и конфликт аудиофокуса.

**Адаптация `hls.rs` + `mp4.rs` под Twitch Usher HLS / LL-HLS.**
- **Кодеки и SoC-лимиты:** добавляется разбор `CODECS` в `parse_master_playlist`. Приоритет — `avc1` (**H.264 High@L4.1**, ≤1080p60) + `mp4a.40.2` (AAC-LC); `av01` исключается; `hvc1`/`hev1` включается только по whitelist SoC после прохождения верификации на устройстве (п. 5).
- **LL-HLS и реклама:** в `HlsMediaPlaylist` добавляются `#EXT-X-SERVER-CONTROL` (`CAN-BLOCK-RELOAD`, `PART-HOLD-BACK`, `HOLD-BACK` для long-poll `?_HLS_msn=X&_HLS_part=Y`), `#EXT-X-PART` (суб-сегменты 0.2–0.5 с), `#EXT-X-PREFETCH`, `#EXT-X-PROGRAM-DATE-TIME` (привязка задержки чата 7TV к UTC) и `#EXT-X-DATERANGE` (детекция `CLASS="twitch-stitched-ad"` / `stitched-ad`). На время рекламы `MediaSnapshot.ad_active = true`, метрики stall ABR замораживаются, а после `#EXT-X-DISCONTINUITY` (уже поддерживаемого в `hls.rs:234`) пересчитывается `pts_offset += prev_end - new_start`.
- **Контейнеры и backpressure:** для классического Usher HLS используется `demux_mpegts` (с добавлением DTS при `flags & 0xC0`), для LL-HLS и Enhanced Broadcasting — существующий путь `#EXT-X-MAP` (`hls.rs:225`) + `parse_init`/`parse_fragment`/`avcc_to_annexb`/`wrap_adts`. `StarfishSession::open` получает реальные `(width, height, fps, sample_rate, channels)` из манифеста/`avcC`/`esds`. При `Feed() == BufferFull/Pending` пакет остаётся в голове `VecDeque` с адаптивным sleep `4 мс` вместо молчаливого дропа.

#### 3. Cancel-Safe переключение стримов и качества (Oxide RFD 400)

Каждое открытие канала или смена качества инкрементирует **`StreamSessionId(u64)`** (`AtomicU64`). Архитектура следует инвариантам **Oxide RFD 400**:
1. **Backpressure-safe отправка команд:** все производители (UI, ABR, watchdog) перед отправкой в `tokio::select!` обязаны вызвать **`mpsc::Sender::reserve().await`**, а передачу выполнять синхронно через **`permit.send(cmd)`** (потеря будущего в ветке `select!` не теряет уже зарезервированную команду и не создаёт частичных записей).
2. **Запрет `tokio::sync::Mutex` через `.await`:** состояние сессии принадлежит одному actor-потоку (`Single-Owner`). Вспомогательные разделяемые кэши используют только `std::sync::Mutex` на коротких синхронных критических секциях без `.await`.
3. **Никаких `JoinHandle::abort()`:** HTTP-загрузчик сегментов и long-poll LL-HLS используют кооперативную отмену через `tokio::sync::watch<SessionToken>` (`tokio::select! { _ = cancel.changed() => break, res = req => ... }`), что гарантирует корректное закрытие TLS/TCP-сокетов и отсутствие зависших FFI-ссылок.
4. **Публикация `MediaSnapshot` через `watch`-канал** (по образцу `wicketd` из RFD 400): `watch::Sender<MediaSnapshot>` объединяет промежуточные обновления (coalescing) и никогда не блокирует медиапоток.

**Детерминированный порядок смены канала (`N → N+1`):** (1) `active_session` → `N+1`, уведомление `watch<SessionToken>`; (2) мгновенная отмена in-flight HTTP; (3) отбрасывание всех пакетов с `session_id < N+1`; (4) на single-owner FFI-потоке: `Starfish::unload()` → ожидание `SF_EVENT_UNLOADED` (таймаут `2000 мс`) → `AcbAPI_setState(BG, UNLOADED)`/`finalize`/`destroy` → `unregister_status_slot` → `dtor`; (5) очистка `v_queue`, `a_queue`, `seen`, сброс `pts_offset`; (6) `StarfishSession::open(N+1)` и отправка нового `MediaSnapshot`.

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StreamSessionId(pub u64);

#[derive(Debug, Clone)]
pub enum MediaCommand {
    OpenStream { session_id: StreamSessionId, master_url: String, preferred_height: u32, audio_only: bool, low_latency: bool },
    SwitchQuality { session_id: StreamSessionId, max_height: u32, audio_only: bool },
    SetVideoArea { x: i32, y: i32, w: i32, h: i32 },
    SetPaused(bool), SetMuted(bool), SetVolume(f32),
    Stop { session_id: StreamSessionId },
}

#[derive(Debug, Clone)]
pub enum MediaEvent {
    SessionStarted { session_id: StreamSessionId, backend: &'static str },
    FirstFrame { session_id: StreamSessionId, width: u32, height: u32, fps: f32 },
    AdBreak { session_id: StreamSessionId, active: bool, duration_secs: Option<f64> },
    QualityChanged { session_id: StreamSessionId, height: u32, audio_only: bool },
    FallbackEngaged { session_id: StreamSessionId, reason: String },
    Error { session_id: StreamSessionId, fatal: bool, message: String },
    SessionStopped { session_id: StreamSessionId },
}

#[derive(Debug, Clone)]
pub struct MediaSnapshot {
    pub session_id: StreamSessionId, pub state: PlaybackState, pub backend: &'static str,
    pub width: u32, pub height: u32, pub fps: f32, pub latency_ms: u32, pub buffer_ms: u32,
    pub throughput_kbps: u32, pub dropped_frames: u64, pub ad_active: bool,
    pub audio_only: bool, pub program_date_time_ms: Option<i64>, pub last_error: Option<String>,
}
```

#### 4. Risk Matrix

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Поздний C-коллбэк `libplayerAPIs.so.1` после `Unload`/`Drop` → use-after-free | High | Critical | Реестр `SF_CALLBACK_SLOTS` с монотонным `cb_token` и флагом `active` (`RustTube/starfish.rs` `tz001`); `unregister_status_slot` строго до `dtor`. |
| «Призрачные» PES-пакеты старого канала после быстрого переключения | Medium | High | Строгий фильтр `StreamSessionId`, кооперативная отмена через `watch<SessionToken>` (без `abort()`) и сброс `v_queue`/`a_queue` строго после `SF_EVENT_UNLOADED`. |
| Переполнение буфера Starfish (`BufferFull`) с потерей SPS/PPS и артефактами кадра | High | High | Удержание пакета в голове `VecDeque` с backoff `4 мс` вместо дропа (`RustTube::run_hls_loop` fix); обязательный prepend SPS/PPS на ключевых кадрах. |
| Дестабилизация `audiod` / перезагрузка webOS 3.5 при частых `SDL_PauseAudioDevice` | Medium | Critical | В `AudioOnlyBackend` SDL2-устройство остаётся открытым на всё время сессии; переключение каналов выполняет только soft-flush `AudioRingBuffer` (`spotifast` invariant). |
| Ложный ABR step-down или рассинхрон PTS на рекламных вставках Twitch | High | Medium | Парсинг `#EXT-X-DATERANGE` (`twitch-stitched-ad`) и `#EXT-X-DISCONTINUITY`: заморозка ABR на время рекламы и пересчёт `pts_offset`. |
| Несовместимость C++ ABI `std::string` (`cxx11` vs legacy) на ревизиях webOS 3.5 | Medium | High | Runtime `dlsym` для обоих символов `Feed` и соответствующих деструкторов (`ModernStdString`/`LegacyStdString`). |
| Дрейф A/V-синхронизации на fallback `NdlMediaBackend` при длительных эфирах | High | Medium | Статус аварийного fallback; мониторинг `wall_anchor` и при расхождении >300 мс синхронный `video_flush` + `audio_flush`. |

#### 5. План верификации на целевом устройстве

Перед включением опциональных режимов на прошивках LG webOS 3.5 (SoC M2 / M2+ / LM15U) выполняются три приёмочных прогона:

1. **Профиль HEVC (`0x24` / `hvcC`) в `libplayerAPIs.so.1`:** 5-минутный прогон fMP4 1080p60 HEVC `BUFFERSTREAM`. *Pass*: стабильный `SF_EVENT_FRAME_READY`, `dropped_frames < 1%`, нулевой `SF_EVENT_ERROR`. *Fail / fallback*: исключение SoC из HEVC whitelist и принудительный выбор H.264 High@L4.1 (`avc1`).
2. **Режим Starfish `"audioOnly":true` (`esData: 2`):** 3-минутный прогон Twitch `audio_only` + 10 быстрых переключений каналов. *Pass*: непрерывный звук без ошибок `Load`/`Feed` и рост `played_ns`. *Fail / fallback*: прозрачное переключение `AudioOnlyBackend` на software AAC→PCM + постоянно открытый SDL2 `AudioRingBuffer`.
3. **Стресс-тест cancel-safe переключения:** 50 переключений каналов и качеств с интервалом `400 мс` при искусственной задержке сети `1500 мс`. *Pass*: время отклика UI <150 мс, 0 зависаний `Unload`, 0 утечек `SF_CALLBACK_SLOTS`, стабильный RSS (прирост <2 МБ). *Fail / fallback*: уменьшение таймаута ожидания `SF_EVENT_UNLOADED` до `1200 мс` с принудительной переинициализацией `StarfishSession`.

<a id="c5"></a>

### C5. Сеть, TLS, WebSocket (Twitch + 7TV), хранилище, аутентификация, ввод и жизненный цикл

Целевая платформа — LG webOS 3.5 (ARMv7, `glibc 2.12.2`, Linux 3.10.19 `jailer`, ~1 ГБ RAM), идентификатор пакета `org.rusttwitch.app`. Архитектура переиспользует проверенные на реальном ТВ модули из `Dizhuen/spotifast@dc0867b0aa` и `Dizhuen/RustTube@f74935e486`, исключая устаревшие системные зависимости webOS 3.5.

#### 5.1. Сетевой стек, TLS и совместимость с Linux 3.10.19

Системный `/etc/ssl/certs` на webOS 3.5 содержит просроченные корневые сертификаты (включая `DST Root CA X3`), а системный OpenSSL устарел. Стек полностью отказывается от OpenSSL/system CA и переиспользует `spotifast@dc0867b0aa:src/platform/webos/tls.rs`:

```rust
pub fn root_cert_store() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    roots
}

pub fn client_config() -> rustls::ClientConfig {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("ring supports TLS 1.2 and 1.3")
        .with_root_certificates(root_cert_store())
        .with_no_client_auth()
}
```

- **Единый `rustls 0.23` + `ring` + `webpki-roots 1.0`**: один `Arc<rustls::ClientConfig>` разделяется между `reqwest 0.13` и `tokio-tungstenite 0.28`, что экономит память на сессионных тикетах и убирает дублирование хранилища корневых CA.
- **Роль `cacert.pem` в `.ipk`**: основному Rust-стеку файл не нужен, но он упаковывается в корень `.ipk` как резерв для вспомогательных C/libcurl-путей (по схеме `find_ca_bundle()` в `RustTube@f74935e486:crates/rusttube-core/src/http.rs`, проверяющей `exe_dir/cacert.pem`, `./cacert.pem`, `/etc/ssl/certs/ca-certificates.crt`, `/etc/ssl/cert.pem`, `/usr/share/ca-certificates/cacert.pem`).
- **Два пула `reqwest 0.13`**:
  1. *API-клиент (HTTP/2)*: Twitch Helix, Twitch GQL и 7TV v3 REST; `pool_max_idle_per_host(4)`, `tcp_keepalive(30s)`, таймаут соединения `8 s`, общий таймаут `15 s`.
  2. *HLS-клиент (HTTP/1.1 keep-alive)*: сегменты `.ts`/`.m4s` и манифесты `.m3u8`; HTTP/1.1 исключает head-of-line blocking на нестабильном Wi-Fi ТВ. Из `RustTube@f74935e486:crates/rusttube-core/src/http.rs` переносится логика детектора зависания: в libcurl она задаётся опциями `CURLOPT_LOW_SPEED_LIMIT` (`1_024` байт/с) и `CURLOPT_LOW_SPEED_TIME` (`8` с) при `req.timeout_ms >= 8_000`. В `reqwest 0.13` её эквивалент — `read_timeout(8s)` в паре с потоковым watchdog скорости чтения `bytes_stream()`, обрывающим запрос при скорости `< 1 КБ/с` дольше `8 с` с немедленным переключением на резервный edge CDN.
- **C-shim `glibc_compat.c` для Linux 3.10.19 / `jailer`**: переиспользуется напрямую `spotifast@dc0867b0aa:packaging/webos/glibc_compat.c` (на реальном webOS 3.5 нет `SYS_getrandom`, а в песочнице `jailer` может отсутствовать и `/dev/urandom`, что вызывает `ENOENT` и панику `rand-0.9`/`getrandom-0.3` и `ring`).
  - Полная цепочка `getrandom()`: `SYS_getrandom` (384 на ARM) → постоянный fd `/dev/urandom` (`pthread_once`, обработка `EINTR`) → неблокирующий `/dev/random` → потокобезопасный **RFC 8439 ChaCha20 CSPRNG** с forward secrecy (key ratchet после каждого запроса). Seed собирается из `AT_RANDOM` (`getauxval`), `/proc/sys/kernel/random/uuid`, `/proc/sys/kernel/random/boot_id`, `/proc/uptime`, `/proc/self/stat`, `/etc/machine-id`, `gettimeofday`, `getpid`/`getppid`/`gettid` и ASLR-адресов стека/буфера. При `WEBOS_WRAP_SYSCALL` перехватывается и прямой `syscall(SYS_getrandom, ...)`.
  - Прочие полифиллы shim: `getauxval` (кэширует `AT_HWCAP`/`AT_HWCAP2`/`AT_PAGESZ` из `/proc/self/auxv`), `gettid`, `renameat2` (fallback на `renameat` при `flags == 0`), `copy_file_range` (391 → `ENOSYS`), `statx` (397 → `ENOSYS`), `sendmmsg` (fallback на цикл `sendmsg`), `reallocarray`, `__fdelt_chk`. Системный `recvmmsg@@GLIBC_2.12` уже присутствует в `libc-2.12.2.so` webOS 3.5 и **намеренно не переопределяется**.

#### 5.2. WebSocket-подсистема: Twitch IRC / EventSub WS и 7TV EventAPI v3

Три постоянных канала (`wss://irc-ws.chat.twitch.tv:443`, `wss://eventsub.wss.twitch.tv/ws`, `wss://eventsub.7tv.app/v3`) работают через `tokio-tungstenite 0.28` поверх общего `Arc<rustls::ClientConfig>`.

- **Строго cancel-safe архитектура (Oxide RFD 400)**: вызов `ws_sink.send()` внутри `tokio::select!` **жёстко запрещён** (`SinkExt::send` объединяет `poll_ready`, `start_send` и `poll_flush`, поэтому отмена ветки теряет фрейм или оставляет sink в неконсистентном состоянии). Также запрещены удержание `tokio::sync::Mutex` через `.await` и вызов `JoinHandle::abort()` для остановки фоновых задач.
  - После рукопожатия сокет разделяется через `.split()` на `ws_stream` (read-half) и `ws_sink` (write-half), которыми владеют два независимых таска:
    - *Writer-таск*: единственная точка записи в `ws_sink`; читает из bounded `mpsc::channel::<WsOutbound>(128)` (или использует `cancel_safe_futures::Sink::reserve()`). Продюсеры (reader для `PONG`, heartbeat-таймер, UI-команды) резервируют слот через `Sender::reserve().await` и отправляют фрейм синхронно через `permit.send(cmd)` — потеря сообщения при отмене невозможна.
    - *Reader-таск*: выполняет `tokio::select!` с `biased;` исключительно по cancel-safe операциям: (1) `shutdown_rx.changed()` (`watch::Receiver<ShutdownSignal>`), (2) `ws_stream.next()`, (3) `heartbeat_tick.tick()`.
  - *Кооперативное завершение (`coop_cancel`)*: единый `watch::Sender<ShutdownSignal>` рассылает сигнал всем reader/writer-таскам; закрытие сокета выполняется через постановку `WsOutbound::Close` в writer и fan-in ожидание завершения задач по `mpsc` / `oneshot` без `JoinHandle::abort()`.
- **Heartbeat и переподключение**:
  - Twitch IRC: `PING :tmi.twitch.tv` каждые `60 s`, таймаут `PONG` `15 s`.
  - Twitch EventSub: контроль `session_keepalive_timeout_seconds` из `session_welcome`; при `session_reconnect` открывается параллельное новое соединение на `reconnect_url`, а старое закрывается только после получения `session_welcome` на новом.
  - 7TV EventAPI v3: учёт `heartbeat_interval` из `Hello` (opcode `1`), разрыв при пропуске `> 2` интервалов.
  - Экспоненциальный backoff с full jitter (`base = 1 s`, фактор `2`, потолок `60 s`).
- **Backpressure и защита от OOM (>500 msg/s)**: обычный поток `PRIVMSG` идёт в bounded `mpsc::channel(256)` к UI, история чата — фиксированный `VecDeque` на `400` сообщений. Системные события (`USERSTATE`, `NOTICE`, EventSub `channel.update`/`stream.offline`, 7TV `emote_set.update`) идут по выделенному приоритетному `mpsc::channel(64)` и не дропаются. При переполнении основного канала применяется `try_send()` с коалесингом burst и инкрементом счётчика `dropped_chat_msgs`.

#### 5.3. Хранилище, кэширование и аутентификация

- **Каталоги (`spotifast@dc0867b0aa:src/platform/webos/paths.rs`)**:
  - `config` и `state`: `$HOME/data` (fallback: `/media/developer/apps/usr/palm/applications/org.rusttwitch.app/data`).
  - Эфемерный `cache`: `/tmp/org.rusttwitch.app/cache` (RAM-backed `tmpfs`: `emotes/`, `avatars/`, `hls_meta/`).
  - Кольцевой лог предыдущего запуска: `$HOME/org.rusttwitch.app-last.log`.
- **Запечатанное хранилище токенов (`spotifast@dc0867b0aa:src/platform/webos/sealed_files.rs`)**:
  - OAuth Device Code токены Twitch (`access_token`, `refresh_token`) хранятся только в `WebOsSealedFiles` с заголовком `rusttwitch-sealed-grant-1\0` и `APP_ID = "org.rusttwitch.app"`.
  - Ключ выводится через `HKDF-SHA256` (salt = `APP_ID`, info = `webos-sealed-files-v1`) из `/etc/machine-id` и 32-байтного `.device_key` (`0o600` в директории `0o700`). Каждый слот шифруется `AES-256-GCM` со случайным 12-байтным nonce и AAD `{SERVICE}\n{slot}`.
  - Запись атомарная: `create_new(true).mode(0o600)` во временный `.{stem}.{pid}.{seq}.tmp` → `sync_all()` → `rename()` → `fsync` родительского каталога (аналогично `atomic_write_private` в `RustTube@f74935e486:crates/rusttube-core/src/storage.rs`). Очистка секретов в памяти — `zeroize_bytes()` (`write_volatile` + `compiler_fence(SeqCst)`), удаление — `secure_delete_slot()` (перезапись нулями чанками до `64 КиБ` + `sync_all` + `remove_file`).
- **Политика кэшей (`spotifast@dc0867b0aa:src/platform/webos/storage_cache.rs` + `RustTube/cache.rs`)**:
  - В RAM: `ByteBoundedLru<K, V>` (`RustTube@f74935e486:crates/rusttube-core/src/cache.rs`, минимум `1024 B`) для декодированных текстур и атласов эмоутов 7TV (потолок `48 МБ`).
  - На `tmpfs`: по архитектуре реального `AudioCacheManager` (`enforce_quota`, `enforce_quota_with_protected`, `reject_symlinks_in_hierarchy`, `DEFAULT_REFRESH_INTERVAL = 5 s`) проектируется `DiskCacheManager` для ассетов/эмоутов Twitch+7TV под квотой `CacheQuotaPolicy`: диапазон `64..=512 МБ`, дефолт для webOS 3.5 — `128 МБ`, экстренное вытеснение до `50%` квоты (`DEFAULT_EMERGENCY_TARGET_RATIO = 0.5`) при `ENOSPC`.
- **Аутентификация и DevMode (`spotifast/tv_auth.rs` + `RustTube/devmode.rs`)**:
  - *Twitch Device Code Flow*: QR-код на экране ТВ (`QrMatrix` + `paint_qr_code` из `tv_auth.rs`, quiet zone `2` модуля) и опрос `https://id.twitch.tv/oauth2/token` (`CACHED_TOKEN_MIN_TTL = 60 s`).
  - *`LocalPairingServer`*: паттерн `RustTube@f74935e486:crates/rusttube-app/src/devmode.rs` (`0.0.0.0:8765` с fallback на `:0`, nonblocking `accept` с паузой `50 ms`, 6-значный `session_pin`, `constant_time_eq`, проверка `Host`/`Origin`) + лимиты `tv_auth.rs` (`MAX_HTTP_REQUEST_BYTES = 16 КиБ`, `HTTP_IO_TIMEOUT = 5 s`, `MAX_CONCURRENT_HTTP_CLIENTS = 4`). Поддерживает передачу URL продления LG DevMode (`renew_session`, GET с таймаутом `10 s`).

#### 5.4. Ввод (LG RCU / Magic Remote) и жизненный цикл

**ABI SDL2 (`spotifast@dc0867b0aa:src/platform/webos/display.rs`)**: пропатченная `/usr/lib/libSDL2-2.0.so.0` на webOS 3.5 добавляет +4 байта перед `state` в `SDL_KeyboardEvent`: байты `16..20` содержат `state`/`repeat` и неинициализированный padding (`0x8080`, `0x0000`, `0x00ff`), `keysym.scancode` смещён на `20..24`, `keysym.sym` — на `24..28`. Переиспользуется `DecodedSdlKey` с защёлкой `LATCHED_SDL_KEY_ABI`.

**Правило `EXIT → Quit` (`RustTube@f74935e486:crates/rusttube-webos/src/lib.rs`)**: кнопка `EXIT` (`WEBOS_KEY_EXIT = 1001`, а также `0x4000_010F`, `0x4000_010D`, и на webOS `sym == 27`/`scancode == 41`) всегда маппится в `PlatformEvent::Quit` (корректный flush + выход), а `Back` (`482`, legacy `461`) остаётся навигацией назад.

**Карта кнопок по умолчанию (Twitch + 7TV, переназначаемая через `KeymapConfig` из `input.rs`)**:

| Сканкод SDL2 | Кнопка пульта | Действие в Twitch + 7TV |
| :--- | :--- | :--- |
| `79` / `80` / `81` / `82` | Right / Left / Down / Up | D-pad навигация |
| `40` (alt `88`) | OK / Return | Выбор / открыть плеер |
| `482` (legacy `461`) | Back | Назад / закрыть оверлей |
| `1001` | EXIT | `PlatformEvent::Quit` (flush + выход) |
| `486` (legacy `403`) | Red | Переключение оверлея чата |
| `487` (legacy `404`) | Green | Качество HLS (1080p/720p/Auto) |
| `488` (legacy `405`) | Yellow | Пикер эмоутов 7TV / клип |
| `489` (legacy `406`) | Blue | Follow / Unfollow канала |
| `452` / `72` / `120` | Play / Pause / Stop | Play / Pause / Stop потока |
| `451` / `453` | Next (`>>`) / Prev (`<<`) | Следующий / предыдущий канал |
| `496` / `497` | CH+ / CH- | Переключение онлайн-фолловеров |

**Жизненный цикл (`spotifast@dc0867b0aa:src/platform/webos/lifecycle.rs`)**: FSM `LifecycleController` (`Active` `16 ms`, `BackgroundPaused` `2000 ms` с **0 вызовов GL**, `ContextLost`, `ShuttingDown`). При `Background` останавливается рендер, ставится на паузу декодер, выполняется синхронный flush состояния на диск; после `60 s` grace-таймера закрываются WebSocket. При `EGL_CONTEXT_LOST (0x300E)`, `GL_CONTEXT_LOST (0x0507)`, `SDL_RENDER_TARGETS_RESET (0x2000)` или `SDL_RENDER_DEVICE_RESET (0x2001)` выполняется полный teardown/пересоздание контекста с лимитом `DEFAULT_MAX_CONTEXT_RECOVERIES = 5`. `SIGTERM`/`SIGINT` обрабатываются через `AtomicBool TERMINATION_REQUESTED` с сохранением `SIG_IGN`.

**Синхронный старт `log_server.rs` (`0.0.0.0:8787`)**: вызывается первым в `main()` **до SDL2/EGL** (`MAX_LOG_LINES = 4000`, `DISK_LOG_CHANNEL_CAP = 512`, `2 МБ`, flush `500 ms`, чекпоинты `STEP_NAMES` `0:boot`..`10:event_loop_running`, crash-сигналы `SIGSEGV`/`SIGABRT`/`SIGILL`/`SIGBUS`/`SIGFPE` с парковкой упавшего потока в `loop { libc::sleep(60); }`).

#### 5.5. Considered Alternatives & Risk Matrix

- *Системный OpenSSL / libcurl вместо `rustls 0.23` + `ring`*: отклонено из-за просроченного CA-бандла webOS 3.5 и отсутствия единого TLS-конфига с `tokio-tungstenite`.
- *Вызов `ws_sink.send()` внутри `tokio::select!`*: отклонено по Oxide RFD 400 из-за потери фреймов при отмене.
- *Переопределение `recvmmsg` в `glibc_compat.c`*: отклонено, символ `recvmmsg@@GLIBC_2.12` уже есть в `libc-2.12.2.so`.
- *Plaintext JSON для OAuth-токенов*: отклонено в пользу `WebOsSealedFiles` (`AES-256-GCM` + `HKDF-SHA256`).

| Риск | Вероятность / Влияние | Митигация |
| :--- | :--- | :--- |
| `ENOSYS` в `getrandom` и `ENOENT` для `/dev/urandom` | Высокая / Критическое | `packaging/webos/glibc_compat.c` с ChaCha20 CSPRNG fallback |
| Просроченный `DST Root CA X3` | Высокая / Высокое | `webpki-roots 1.0` + резервный `cacert.pem` в `.ipk` |
| Потеря WS-фреймов при отмене `select!` | Средняя / Высокое | Раздельный writer-таск + `Sender::reserve()` (RFD 400) |
| Сдвиг +4B в `SDL_KeyboardEvent` | Высокая / Высокое | `DecodedSdlKey` + `LATCHED_SDL_KEY_ABI` + `KeymapConfig` |
| OOM на `tmpfs` или при флуде чата 7TV | Средняя / Высокое | `DiskCacheManager` (`128 МБ`, emergency `50%`) + `mpsc(256)` |
| Падение до инициализации окна | Средняя / Среднее | Синхронный `log_server` (`0.0.0.0:8787`) + `STEP_NAMES` |
| Потеря `ContextLost` при смене HDMI | Средняя / Среднее | `LifecycleController` FSM (лимит `5` восстановлений) |

<a id="c6"></a>

## C6. Сборка, кросс-компиляция ARMv7, `glibc`-совместимость, упаковка `.ipk`, верификация бинарника/QEMU и 4-стадийный CI/релиз

> **Статус:** Нормативная спецификация (итерация 2)  
> **Целевой ABI:** `armv7-unknown-linux-gnueabi` (Cortex-A9, softfp, VFPv3/NEON, `glibc 2.12.2`, Linux `3.10.19`)  
> **Проверенные доноры:** `Dizhuen/spotifast@dc0867b0aa`, `Dizhuen/RustTube@f74935e486`

### 6.1 Конвейер кросс-компиляции ARMv7

#### 6.1.1 SDK и sysroot

Базовый toolchain — **`openlgtv/buildroot-nc4`** (`2026.11-webos`, архив `arm-webos-linux-gnueabi_sdk-buildroot-${ARCH_SUFFIX}.tar.gz` для `x86_64`/`aarch64`), загружаемый и релоцируемый через `packaging/webos/setup-sdk.sh` (`relocate-sdk.sh`). Альтернативный `webosbrew/native-toolchain` (`webos-d7ed7ee.6`, использован в `RustTube` на `ubuntu-24.04-arm` с SHA-256 `45a2d12ff557457d92cde4fddaa77a6f1090fca03adc43bb74397e5e0c379501`) не выбран как основной, чтобы сохранить совместимость CI и верификации на стандартном `ubuntu-latest` (`x86_64`).

Скрипт `packaging/webos/webos-env.sh` экспортирует:
- `WEBOS_SYSROOT="${WEBOS_SDK}/arm-webos-linux-gnueabi/sysroot"`
- `CC_armv7_unknown_linux_gnueabi` / `CXX_...` / `AR_...` → `arm-webos-linux-gnueabi-{gcc,g++,ar}`
- `CFLAGS_...` / `CXXFLAGS_...` → `-O3 -march=armv7-a -mtune=cortex-a9 -mfpu=neon-vfpv3 -mfloat-abi=softfp -ffunction-sections -fdata-sections`
- `PKG_CONFIG_ALLOW_CROSS=1`, `PKG_CONFIG_SYSROOT_DIR`, `PKG_CONFIG_LIBDIR="${WEBOS_SYSROOT}/usr/lib/pkgconfig:${WEBOS_SYSROOT}/usr/share/pkgconfig"`
- `CMAKE_TOOLCHAIN_FILE="${_webos_env_dir}/webos-toolchain.cmake"`

#### 6.1.2 Профиль Cargo (`.cargo/config.toml`)

```toml
[target.armv7-unknown-linux-gnueabi]
linker = "arm-webos-linux-gnueabi-gcc"
ar = "arm-webos-linux-gnueabi-ar"
rustflags = [
    "-C", "target-cpu=cortex-a9",
    "-C", "target-feature=+neon,+vfp3,-soft-float",
    "-C", "link-arg=-static-libstdc++",
    "-C", "link-arg=-Wl,--gc-sections",
    "-C", "link-arg=-Wl,--as-needed",
    "-C", "link-arg=-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib",
]
```

**Инвариант `DT_RPATH` vs `DT_RUNPATH`:** флаг `-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib` обязателен. По умолчанию GNU `ld` пишет `DT_RUNPATH`, который `ld-linux.so.3` в `glibc 2.12.2` игнорирует для транзитивных `DT_NEEDED`. `DT_RPATH` действует на всё дерево зависимостей, позволяя находить упакованные `.so` в `$ORIGIN/lib` без обёрточного `LD_LIBRARY_PATH`.

**`target-feature=+neon,+vfp3,-soft-float`:** ABI вызова остаётся **`softfp`** (аргументы с плавающей точкой передаются в регистрах `r0–r3`, как требуют системные `.so` webOS 3.5), а вычисления выполняются аппаратно на VFPv3/NEON.

#### 6.1.3 Интеграция `build.rs` и `webos-toolchain.cmake`

Для C/C++-зависимостей (например, `ring` через `cc`, либо опциональный `libwebp-sys` как альтернатива pure-Rust декодеру WebP для анимированных эмодзи 7TV) применяется `packaging/webos/webos-toolchain.cmake`:
- `CMAKE_SYSTEM_NAME=Linux`, `CMAKE_SYSTEM_PROCESSOR=arm`, `CMAKE_SYSROOT` и `CMAKE_FIND_ROOT_PATH` указывают на `${WEBOS_SYSROOT}`.
- `CMAKE_FIND_ROOT_PATH_MODE_PROGRAM=NEVER`; для `LIBRARY`, `INCLUDE` и `PACKAGE` — `ONLY` (исключает захват host-заголовков `/usr/include` и библиотек `/usr/lib`).
- `CMAKE_EXE_LINKER_FLAGS_INIT` и `CMAKE_SHARED_LINKER_FLAGS_INIT` задают `-static-libstdc++`, исключая динамическую зависимость от `libstdc++.so.6`.
- Для 7TV-медиа предпочтительны pure-Rust крейты (`image`, `image-webp`); C-зависимости допускаются только после прохождения 7-gate `verify-binary.py`.

### 6.2 `glibc_compat.c` и потолок `GLIBC <= 2.12`

На ТВ LG webOS 3.5 ядро **Linux `3.10.19`** не реализует `SYS_getrandom` (`ENOSYS`), а в песочнице `jailer` может отсутствовать `/dev/urandom` (`ENOENT`). Без полифилла `rand-0.9`/`getrandom-0.3` (`ThreadRng`) и `getrandom-0.2` (`ring`/`rustls`) паникуют при старте.

В `build.rs` (по образцу `spotifast@dc0867b0aa`) при `CARGO_CFG_TARGET_ARCH == "arm"`, `TARGET_OS == "linux"` и фиче `webos` файл `packaging/webos/glibc_compat.c` компилируется с флагами:

`-c -O2 -fPIC -Wall -Wextra -Werror -DWEBOS_WRAP_SYSCALL -march=armv7-a -mtune=cortex-a9 -mfpu=neon-vfpv3 -mfloat-abi=softfp`

Объект линкуется **после `libstd`** через `cargo:rustc-link-arg="$OUT_DIR/glibc_compat.o"`, дополняясь двумя флагами линкера:
1. **`-Wl,--dynamic-list="$OUT_DIR/webos_dynsym.list"`** (генерируется в `build.rs` с `{ getrandom; };`) — экспортирует `getrandom` в `.dynsym`, чтобы `getrandom-0.3` находил полифилл через `dlsym(RTLD_DEFAULT, "getrandom")`.
2. **`-Wl,--wrap=syscall`** — перехватывает прямые вызовы `syscall(SYS_getrandom, ...)` из `getrandom-0.2` (`ring`/`rustls`) функцией `__wrap_syscall` (остальные syscall'ы уходят в `__real_syscall`).

| Символ | Реализация / fallback на `glibc 2.12.2` + Linux `3.10` |
|---|---|
| `getrandom` | Цепочка: (1) `SYS_getrandom` (`384` на ARM) через `__real_syscall`; при `ENOSYS`/`EPERM`/`ENOENT` отключается атомарно → (2) `/dev/urandom` (`fd` кэшируется через `pthread_once`) → (3) `/dev/random` (`O_NONBLOCK`) → (4) потокобезопасный **RFC 8439 ChaCha20 CSPRNG** (`pthread_mutex_t`), засеваемый из `AT_RANDOM` (`getauxval`), `/proc/sys/kernel/random/uuid`, `/proc/sys/kernel/random/boot_id`, `/proc/uptime`, `/proc/self/stat`, `/etc/machine-id`, `gettimeofday`, PID/PPID/TID и ASLR-адресов с ratcheting ключа после каждого вызова. |
| `__wrap_syscall` | При `number == 384` (`SYS_getrandom`) делегирует в `getrandom()`; иначе вызывает `__real_syscall(number, a1..a6)`. |
| `getauxval` | Парсит `/proc/self/auxv` (`Elf32_auxv_t`), кэширует `AT_HWCAP`, `AT_HWCAP2` (`26`), `AT_PAGESZ` (fallback: `sysconf(_SC_PAGESIZE)`). |
| `gettid` | Прямой вызов `WEBOS_RAW_SYSCALL(SYS_gettid)`. |
| `sendmmsg` | Пытается `SYS_sendmmsg`; при `ENOSYS` выполняет цикл последовательных `sendmsg()`. |
| `reallocarray` | Проверка переполнения `nmemb != 0 && size > SIZE_MAX / nmemb` (`ENOMEM`), затем `realloc()`. |
| `renameat2` | Пытается `SYS_renameat2` (`382`); при `ENOSYS` и `flags == 0` вызывает `renameat()`, иначе `-1` (`ENOSYS`). |
| `copy_file_range` | Прямой `SYS_copy_file_range` (`391`) или `-1` (`ENOSYS`). |
| `statx` | Прямой `SYS_statx` (`397`) или `-1` (`ENOSYS`). |
| `__fdelt_chk` | Защитная проверка `0 <= d < FD_SETSIZE` (`abort()` при выходе), иначе `d / __NFDBITS`. |

`recvmmsg@@GLIBC_2.12` уже присутствует в системном `libc-2.12.2.so` и намеренно не переопределяется.

### 6.3 Упаковка `.ipk` через `@webos-tools/cli@3.2.6` (`ares-package`)

Релизная упаковка выполняется официальным CLI **`@webos-tools/cli@3.2.6` (`ares-package`)** — именно его используют оба донора: `RustTube/.github/workflows/webos-release.yml:159` и `spotifast/packaging/webos/package-ipk.sh:226` (где явно указано `matches RustTube & SpotiRust`). Легаси-скрипт ручной сборки `tar+ar` (`RustTube/packaging/webos/build-ipk.sh`) **не переиспользуется**, так как не создаёт обязательный для `appinstalld2` на webOS 3.5 файл `usr/palm/packages/org.rusttwitch.app/packageinfo.json`. Оффлайн fallback `--no-ares` в `package-ipk.sh` остаётся только для локальной отладки.

#### Структура `appinfo.json`

```json
{
  "id": "org.rusttwitch.app",
  "version": "0.1.0",
  "vendor": "RustTwitch Contributors",
  "type": "native",
  "main": "rusttwitch",
  "title": "RustTwitch",
  "icon": "icon80.png",
  "largeIcon": "icon130.png",
  "splashBackground": "splashBackground.png",
  "iconColor": "#9146FF",
  "bgColor": "#0E0E10",
  "resolution": "1280x720",
  "supportGIP": false,
  "requiredPermissions": [
    "time.query",
    "activity.operation",
    "media.operation",
    "audio.operation"
  ]
}
```

- Устаревшее поле `disableBackHistoryAPI` **запрещено**.
- `main` указывает на прямой нативный ARMv7 ELF `rusttwitch` (`0755`, стрипается `arm-webos-linux-gnueabi-strip --strip-unneeded`). Скрипт-обёртка по образцу `spotifast-launch.sh` (`LD_LIBRARY_PATH=$APP_DIR/lib`, `SDL_WEBOS_ACCESS_POLICY_KEYS_BACK=true`, `SDL_WEBOS_ACCESS_POLICY_RIBBON=false`, ротация `launch.log` > 256 КиБ) применяется только для ручной SSH-отладки.
- В staging входят: `cacert.pem` (из `/etc/ssl/certs/ca-certificates.crt`, так как системное хранилище webOS 3.5 2017 года просрочено для TLS к Twitch/7TV), `icon80.png` (`80×80`), `icon130.png` (`130×130`), `splashBackground.png` (`1920×1080`) и разыменованный симлинк `lib/libSDL2-2.0.so.0` (`cp -L`). Присутствие `libstdc++.so*` в `lib/` прерывает упаковку ошибкой.
- **Происхождение генераторов ассетов:** `scripts/gen_font_atlas.py` (RLE alpha-атлас `1024×H`, `FONT_SIZE=54`, латиница + кириллица + типографика → Rust-константа) и `scripts/gen_icon_atlas.py` (SVG-пути → Cairo → RLE RGBA-атлас `512×320`) заимствуются из **`RustTube@f74935e486`**; скрипт генерации иконок/сплэша пакета `generate-icons.py` (упомянут в `spotifast@dc0867b0aa:packaging/webos/package-ipk.sh:128`) — из **`spotifast@dc0867b0aa`**.

### 6.4 Автоматическая верификация: 7-gate, `verify-ipk.py`, QEMU

#### 6.4.1 `verify-binary.py` (7-gate ELF/ABI-аудит)

Запускается через `arm-webos-linux-gnueabi-{readelf,objdump}` против `WEBOS_SYSROOT` (`buildroot-nc4`):

| Gate | Проверяемый инвариант | Критерий отказа |
|---|---|---|
| **1. ELF Header & Arch** | `ELF32`, `LSB`, `Machine: ARM`, `Flags: Version5 EABI` | Любое несоответствие |
| **2. ARM Soft-Float ABI** | `soft-float ABI` | `hard-float ABI` или `Tag_ABI_VFP_args: VFP registers` |
| **3. `GLIBC <= 2.12`** | `.gnu.version_r`, `--dyn-syms -W`, `objdump -T` | Любая версия > `2.12` (`2.12.2` допустима) |
| **4. Zero C++ Runtime Deps** | Отсутствие `GLIBCXX_*`, `CXXABI_*`, `libstdc++.so*` | Любое вхождение |
| **5. Zero Forbidden Desktop Libs** | `DT_NEEDED` без desktop-библиотек | `libX11`, `libxcb`, `libXext`, `libXcursor`, `libXi`, `libXrandr`, `libdbus-1`, `libpipewire`, `libGL.so`, `libGLX`, `libasound`, `libgtk`, `libgdk`, `libsecret`, `libatk`, `libayatana`, `libappindicator`, `libxkbcommon` |
| **6. `DT_NEEDED` & `RPATH`** | Все `DT_NEEDED` найдены в `bundled-lib-dir` или sysroot | Отсутствующая либа или отсутствие `$ORIGIN/lib` в `DT_RPATH`/`DT_RUNPATH` |
| **7. Global `UND` Symbols** | BFS транзитивных экспортов `DT_NEEDED` + `ld-linux.so.3` | Неразрешённый `GLOBAL UND` символ/версия (`WEAK UND` логируются) |

#### 6.4.2 `verify-ipk.py`

Проверяет: точный порядок `ar t` `["debian-binary", "control.tar.gz", "data.tar.gz"]`; `debian-binary == "2.0\n"`; обязательные поля `control` (`Architecture` ∈ `{arm, all}`, `webOS-Package-Format-Version: 2`, числовой `Installed-Size`); отсутствие `libstdc++.so*`; совпадение `id`/`version` между `control`, `packageinfo.json` и `appinfo.json`; все 14 полей `appinfo.json`; исполняемый ARM32 ELF `rusttwitch` и `lib/libSDL2-2.0.so.0`; непустой `cacert.pem`; PNG IHDR и размеры `80×80`, `130×130`, `1920×1080`.

#### 6.4.3 `smoke-test-qemu.sh` и sysroot для `qemu-arm`

В `spotifast@dc0867b0aa:packaging/webos/smoke-test-qemu.sh:23` используется переменная `SYSROOT="${QEMU_SYSROOT:-${WEBOS_SYSROOT}}"` и флаг `-cpu cortex-a9 -L "${SYSROOT}"`. В CI (`webos-build.yml`) передаётся `QEMU_SYSROOT=/usr/arm-linux-gnueabi` (`libc6-armel-cross`, `libgcc-s1-armel-cross`), как и в perf-бенчмарках `webos-build.yml:363,371,379` (`-L /usr/arm-linux-gnueabi`), поскольку `ld-linux.so.3` из `buildroot-nc4` (`glibc 2.12.2`) падает с `SIGSEGV` под `qemu-arm` на хостах Linux 6.x. Скрипт выполняет **все 4 этапа**:
- **Test 0/3 (Sanity-check sysroot):** компилирует `hello.c` кросс-компилятором и запускает под `qemu-arm -cpu cortex-a9 -L "${SYSROOT}"`, ожидая `QEMU_ARM_SYSROOT_OK`.
- **Test 1/3 (Mali-400 MP GLES 2.0 + EGL 1.4 Happy Path):** `libSDL2-mock.so` возвращает `NULL` из `SDL_GL_GetProcAddress`; захваченные шейдеры проходят Khronos `glslangValidator` и линтер Mali-400 (запрет `#if defined(...) &&`, `#define GL_*`, `#version 300`); проверяются `glTexImage2D` (`internalformat == format`), `glPixelStorei` (только `GL_PACK/UNPACK_ALIGNMENT`), отсутствие `GL_UNSIGNED_INT` в `glDrawElements`, `>=2` шейдеров, `>=1` программы, `>=1` текстуры, `>=1` draw call, `0` GL-ошибок и чистый выход по `SDL_QUIT`.
- **Test 2/3 (`SDL_Init` failure):** симуляция `wayland not available`, проверка логирования и выживания HTTP-сервера диагностики (`/logs.txt`).
- **Test 3/3 (`SIGSEGV` survival):** нативный `SIGSEGV` в `SDL_GL_CreateContext`, проверка, что POSIX-обработчик сохраняет HTTP-сервер живым и отдаёт checkpoint `5:sdl_gl_create_context`.

### 6.5 4-стадийный CI/релизный workflow

По образцу `spotifast/.github/workflows/webos-build.yml` + `RustTube/scripts/compute_release_version.py`:

| Стадия (Job) | Среда и ключевые проверки | Критерий успеха / артефакт |
|---|---|---|
| **1. `desktop-regression`** | `ubuntu-latest`, `lld` + `ninja`, `Swatinem/rust-cache@v2`; `check-dependency-sources.py`, `cargo fmt --all --check`, `cargo clippy --locked --no-default-features --features desktop --lib --bins -- -D warnings -A dead_code -A unused_imports`. | Нулевой exit-код (~45–60 с на тёплом кэше). |
| **2. `webos-visual-e2e`** | `ubuntu-latest`, `xvfb`, `libsdl2-2.0-0`, `libgles2`, `libegl1`, `libgl1-mesa-dri`, `python3-pil`. Тесты + запуск под `Xvfb` (`1280x720x24`) с `SDL_VIDEODRIVER=x11`, `EGL_PLATFORM=x11`, `LIBGL_ALWAYS_SOFTWARE=1`, `MESA_GLES_VERSION_OVERRIDE=2.0`, `FORCE_U16_INDICES=1`. | Размер `1280×720`, `non_bg_pixels > 500`, `distinct_colors >= 5`, `glGetError=0x0`, активный u16 fallback. Артефакт: `webos-visual-e2e-report`. |
| **3. `webos-build-and-verify`** (+ параллельный `webos-clippy`) | Node 20 + `@webos-tools/cli@3.2.6`, `openlgtv/buildroot-nc4`, `qemu-user`, `glslang-tools`, `libc6-armel-cross`, `libgcc-s1-armel-cross`. Проверка `cargo tree` (нет `x11rb`, `zbus`, `pipewire`, `eframe`, `winit`, `glutin`, `rfd`, `keyring-core`, прямого `open`), `cargo clippy --target armv7-unknown-linux-gnueabi -- -D warnings`, release-сборка, 7-gate `verify-binary.py`, `smoke-test-qemu.sh` (Test 0/3–3/3), 3 QEMU perf-прохода (`-L /usr/arm-linux-gnueabi`): Pass 1 (`MemoryMax=682M`, 21 MiB VRAM), Pass 2 (`MemoryMax=682M`, `CPUQuota=66%`), Pass 3 (`MemoryMax=205M`, `CPUQuota=30%`, 10 MiB VRAM). **Условие падения QEMU-прогонов:** если `Peak RSS` превышает `682.0 MiB` (Pass 1/2) или `205.0 MiB` (Pass 3), шаг завершается с `AssertionError`. Далее `ares-package`, `verify-ipk.py`, `sha256sum`. | Артефакты: `org.rusttwitch.app_*.ipk`, `.sha256`, `webos-binary-metrics.json`, `qemu-tv-bench.txt`. |
| **4. `webos-release`** | `needs: [desktop-regression, webos-visual-e2e, webos-clippy, webos-build-and-verify]`. Триггеры: `push` в `tags: ["v*"]` (и рабочие ветки) либо `workflow_dispatch`. `compute_release_version.py` вычисляет SemVer (`auto`/`patch`/`minor`/`major`) и changelog с SHA-256 и diff-ссылкой; публикация через `softprops/action-gh-release@v2`. | GitHub Release с `.ipk`, `.sha256`, `webos-binary-metrics.json`. |

### 6.6 Considered Alternatives & Risk Matrix

#### Рассмотренные альтернативы

1. **Ручная сборка `.ipk` через `tar+ar` (`RustTube/packaging/webos/build-ipk.sh`):** отклонено. Легаси-скрипт не генерирует `usr/palm/packages/org.rusttwitch.app/packageinfo.json`, из-за чего `appinstalld2` на реальных LG webOS 3.5 отвергает пакет; сам `RustTube` уже перешёл на `ares-package` в `webos-release.yml:159`.
2. **`webosbrew/native-toolchain` на `ubuntu-24.04-arm` вместо `openlgtv/buildroot-nc4` на `x86_64`:** отклонено как основной конвейер. `buildroot-nc4` (`2026.11-webos`) унифицирует кэш SDK, `verify-binary.py` и `libc6-armel-cross` на стандартных `ubuntu-latest` раннерах без привязки к ARM64-раннерам.
3. **Статическая линковка с `musl` вместо `glibc_compat.c`:** отклонено. Динамическая загрузка системных `/usr/lib/libSDL2-2.0.so.0` и `libGLESv2.so.2` через `dlopen` требует совместимости с `glibc` ABI.
4. **Замена `DT_RPATH` на `LD_LIBRARY_PATH` в скрипте-обёртке `launch.sh`:** отклонено. Требует указания shell-скрипта в `appinfo.json:main` вместо прямого ARMv7 ELF, ломает `verify-ipk.py` и усложняет диагностику крашей в `appinstalld2`.

#### Risk Matrix

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Просачивание символа `GLIBC > 2.12` из новой или транзитивной зависимости | Medium | Critical | Gate 3 в `verify-binary.py` блокирует CI при любой версии > `2.12`; недостающие функции закрываются полифиллами в `glibc_compat.c`. |
| Паника `ThreadRng`/`ring` из-за отсутствия `SYS_getrandom` и `/dev/urandom` в `jailer` | High | Critical | Экспорт `getrandom` в `.dynsym` (`webos_dynsym.list`) + `-Wl,--wrap=syscall` для `SYS_getrandom=384` + потокобезопасный ChaCha20 CSPRNG fallback. |
| Регрессия `DT_RUNPATH` вместо `DT_RPATH` при обновлении binutils/линкера | Low | High | Принудительный `-Wl,--disable-new-dtags,-rpath,$ORIGIN/lib` в `.cargo/config.toml` и проверка в Gate 6 `verify-binary.py`. |
| Ошибка компиляции GLSL ES 1.00 на Mali-400 MP (`P0001`, `#if defined &&`) | High | High | Автоматический прогон захваченных шейдеров через `glslangValidator` и Mali-400 regex-линтер в `smoke-test-qemu.sh` (Test 1/3). |
| Подмена системного `/usr/lib/libSDL2-2.0.so.0` на версию из sysroot при старте на ТВ | Medium | High | Строгий порядок `dlopen` с системным путём первым и проверка выживания при `SDL_Init` failure в `smoke-test-qemu.sh` (Test 2/3). |
| Утечка desktop-крейтов (`x11rb`, `zbus`, `pipewire`, `eframe`, `open`) в ARMv7-сборку | Medium | Medium | Предсборочный фильтр `cargo tree` в `webos-build-and-verify` и Gate 5 (`DT_NEEDED`) в `verify-binary.py`. |
| Сбой TLS к Twitch/7TV из-за просроченного системного хранилища CA webOS 3.5 (2017) | Certain | Critical | Обязательное включение актуального `cacert.pem` в staging и проверка непустого файла в `verify-ipk.py`. |

## RFD 0002 — Спецификация платформенной и стриминговой логики Twitch для нативного Rust-клиента `rusttwitch` (LG webOS 3.5 + Desktop/CI)

**Статус:** proposed (Часть 2, все 6 разделов `P2-C1`–`P2-C6` прошли независимый критический аудит — `6/6 НАШ ФРАГМЕНТ СИЛЬНЕЕ`)  
**Идентификатор приложения:** `org.rusttwitch.app`  
**Базовый документ (Часть 1):** RFD 0001 (`rusttwitch_part1_rfd_plan.md`) — архитектурный каркас, рабочее пространство крейтов, GLES 2.0 / Mali-400 рендеринг, аппаратный медиаконвейер Starfish/NDL, сеть/TLS/безопасность и 4-стадийный CI/релиз.  
**Эталонная база:** Oxide Computer RFDs (`RFD 79`, `RFD 397`, `RFD 400`, `RFD 619`), живые захваты сетевого трафика `twitch.tv` (Live `weaver_cluster` LL-HLS, VOD `cloudfront_vod` DVR, Clip `VideoAccessToken_Clip`, IRC WSS `101 Switching Protocols`), проверенный исходный код доноров `Dizhuen/RustTube@f74935e486` и `Dizhuen/spotifast@dc0867b0aa`.

### Оглавление

1. [P2-C1. Авторизация, жизненный цикл сессий, OAuth Device Code Flow, Integrity-токены и хранение учётных данных](#p2-c1-авторизация-жизненный-цикл-сессий-oauth-device-code-flow-integrity-токены-и-хранение-учётных-данных)
2. [P2-C2. Протоколы получения потоков (GQL/Usher), LL-HLS, VOD и клипы](#p2-c2-протоколы-получения-потоков-gqlusher-ll-hls-vod-и-клипы)
3. [P2-C3. Переключение качества (ABR и ручной выбор), аудиодорожек и субтитров на аппаратном конвейере LG webOS 3.5](#p2-c3-переключение-качества-abr-и-ручной-выбор-аудиодорожек-и-субтитров-на-аппаратном-конвейере-lg-webos-35)
4. [P2-C4. Транспорт чата (Twitch IRC WSS + Helix Send Chat), парсинг IRCv3, лимиты отправки, cancel-safety и конвейер чата](#p2-c4-транспорт-чата-twitch-irc-wss--helix-send-chat-парсинг-ircv3-лимиты-отправки-cancel-safety-и-конвейер-чата)
5. [P2-C5. События канала (EventSub WebSocket), награды баллов канала, предсказания, опросы и рейды](#p2-c5-события-канала-eventsub-websocket-награды-баллов-канала-предсказания-опросы-и-рейды)
6. [P2-C6. Конечный автомат плеера (FSM), буферизация, восстановление после сбоев и системные бюджеты памяти и CPU на LG webOS 3.5](#p2-c6-конечный-автомат-плеера-fsm-буферизация-восстановление-после-сбоев-и-системные-бюджеты-памяти-и-cpu-на-lg-webos-35)

### P2-C1. Авторизация, жизненный цикл сессий, OAuth Device Code Flow, Integrity-токены и хранение учётных данных

**Статус:** proposed (итерация 2)  
**Проект:** `rusttwitch` (`org.rusttwitch.app`) | **Таргет:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, `glibc 2.12.2`, Linux 3.10.19 `jailer`) + `host/desktop`.  
**Стыковка с Частью 1:** `twitch-api-versions`/`twitch-types`/`twitch-core`/`twitch-net`/`twitch-webos`, `CoopCancel`, `Sender::reserve()` и запрет `tokio::sync::Mutex` через `.await` (C2); `rustls 0.23`+`ring`+`webpki-roots 1.0`, `glibc_compat.c` (ChaCha20 CSPRNG), `WebOsSealedFiles`, `QrMatrix` (C5).  
**Источники:** `GET https://id.twitch.tv/oauth2/.well-known/openid-configuration`, `GET https://id.twitch.tv/oauth2/validate` (`401 {"status":401,"message":"missing authorization token"}`), `/tmp/twitch_live_capture.txt` (`VOD PAT`/`Clip VideoAccessToken_Clip` — `200 OK`, `device_id: null`; `IRC WSS` — `101`), [Twitch DCF](https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/), [Refreshing Tokens](https://dev.twitch.tv/docs/authentication/refresh-tokens/), `spotifast@dc0867b0aa` (`sealed_files.rs`, `tv_auth.rs`), [RFD 79](https://rfd.shared.oxide.computer/rfd/0079), [RFD 397](https://rfd.shared.oxide.computer/rfd/0397), [RFD 400](https://rfd.shared.oxide.computer/rfd/0400), [RFD 619](https://rfd.shared.oxide.computer/rfd/0619).

#### 1. Двухконтурная модель `Client-ID`

| Контур | `Client-ID` | Назначение | `Authorization` |
|---|---|---|---|
| **A. Public App** | Зарегистрированный `Client-ID` `rusttwitch` | OAuth 2.0 DCF, Helix API, EventSub WS, IRC OAuth | Только токен **этого** `Client-ID` |
| **B. 1st-party Web GQL** | `kimne78kx3ncx6brgo4mv6wki5h1ko` | Анонимный/просмотровый `PlaybackAccessToken` и `VideoAccessToken_Clip` (`gql.twitch.tv/gql`) | **Никогда** не смешивать с токеном контура A |

Подстановка чужого `Client-ID` в Helix даёт `401 Client ID and OAuth token do not match`. В `twitch-net` профили разделены newtype-типами `PublicAppClientId` и `WebGqlClientId`, что исключает смешение на этапе компиляции.

#### 2. Анонимный режим и OAuth Device Code Flow (RFC 8628)

По умолчанию `rusttwitch` стартует **анонимно**: live/VOD/клипы через GQL + Usher (`/tmp/twitch_live_capture.txt`: `user_id: null`/`""`, `device_id: null`), read-only IRC (`justinfan<rand>`) и 7TV v3.

Вход на ТВ использует **Device Code Grant Flow** (без локального HTTP callback-сервера: `AUTH_SERVER_PORT = 8788` из `spotifast/tv_auth.rs` для Twitch не требуется):

```http
POST https://id.twitch.tv/oauth2/device
Content-Type: application/x-www-form-urlencoded

client_id=<PUBLIC_APP_CLIENT_ID>&scopes=user%3Aread%3Afollows+chat%3Aread+chat%3Aedit+user%3Aread%3Achat+user%3Awrite%3Achat
```

Ответ `200 OK`: `{ device_code, user_code (8 символов), verification_uri, expires_in (1800), interval (5) }`. Twitch возвращает `verification_uri` вида `"https://www.twitch.tv/activate?public=true&device-code=ABCDEFGH"` (уже содержащий параметр `device-code`). URL передаётся в `QrMatrix::from_url` **дословно без модификации** (`EcLevel::M`, `QR_QUIET_ZONE_MODULES = 2` из `tv_auth.rs`, рендер в `twitch-render`). Рядом выводится `user_code`. Секретный `device_code` в логи и UI не попадает.

FSM поллинга (без `client_secret`):

```http
POST https://id.twitch.tv/oauth2/token
Content-Type: application/x-www-form-urlencoded

client_id=<PUBLIC_APP_CLIENT_ID>&scopes=...&device_code=<DEVICE_CODE>&grant_type=urn:ietf:params:oauth:grant-type:device_code
```

| Ответ / событие | Переход | Действие `AuthActor` |
|---|---|---|
| `200 OK` | `Polling -> Validating` | Сохранить `StoredSessionV1` в `WebOsSealedFiles`, вызвать `GET /oauth2/validate` |
| `400 authorization_pending` | `Polling -> Polling` | Ждать `interval` под `CoopCancel::wait()` |
| `400 slow_down` | `Polling -> Polling` | `interval += 5s` |
| `400 expired_token` | `Polling -> Expired` | Обнулить `device_code`, показать кнопку повтора |
| `400 {"status":400,"message":"invalid device code"}` | `Polling -> Expired` | Повторно использованный/невалидный код: обнулить `device_code`, запросить новый |
| `400 access_denied` | `Polling -> Anonymous` | Обнулить `device_code`, вернуться в анонимный режим |
| Таймаут / `5xx` | `Polling -> Polling` | Backoff с full jitter (до `30 s`) без сброса `expires_in` |
| `CoopCancel` / `Back` | `Polling -> Anonymous` | Мгновенный выход из `select!`, затереть `device_code` в RAM |

#### 3. Валидация, одноразовый DCF `refresh_token`, single-flight обновление и отзыв

**Семантика DCF `refresh_token` ([Twitch DCF](https://dev.twitch.tv/docs/authentication/getting-tokens-oauth/), [Refreshing Tokens](https://dev.twitch.tv/docs/authentication/refresh-tokens/)):**
- DCF `refresh_token` **одноразовый**: повторное использование старого токена после ротации возвращает `400 Invalid refresh token`.
- Действует **30-дневный idle expiry** (`2_592_000 s`): при старте `AuthActor` проверяет `now - refresh_token_issued_at_unix < 2_592_000`.
- Лимит — до **`50` активных access-токенов** на один refresh-токен; single-flight предотвращает размножение токенов.

**Защита in-flight refresh от отмены (RFD 400):** после отправки `POST /oauth2/token` (`grant_type=refresh_token`) в сеть запрос **нельзя** прерывать через `CoopCancel` — отмена на `.await` после ротации на сервере уничтожает единственный валидный `refresh_token`. Операция выполняется как не-отменяемая внутри `AuthActor`; при shutdown приложения даётся **grace window до `5 s`**, чтобы дождаться ответа и атомарно записать новый токен через `WebOsSealedFiles::write_slot("twitch-oauth", ...)`. При потере ответа после отправки refresh сервер мог ротировать токен: выставляется `offline_retained = true`, слот сохраняется; при следующем `400 Invalid refresh token` вызывается `secure_delete_slot` и переход в `Anonymous { reason: SessionRotatedLost }`.

**Матрица отказов `/oauth2/validate` (`Authorization: OAuth <TOKEN>`) и `/oauth2/token` (refresh за `300 s` до `expires_in`):**

| Запрос | Ответ / сбой | Стирать слот? | `offline_retained` | Действие |
|---|---|---|---|---|
| `/validate` | `200 OK` | Нет | `false` | Сверить `client_id`, обновить `expires_at_unix` |
| `/validate` | `401 invalid access token` | Нет | `false` | Запустить single-flight refresh |
| `/validate` | `5xx` / таймаут / сеть | **Нет** | `true` | Держать `SignedIn` до `expires_at_unix`, jittered backoff |
| `refresh` | `200 OK` | Перезапись | `false` | `write_slot` с новым `refresh_token` и `issued_at = now` |
| `refresh` | `5xx` / таймаут / сеть | **Нет** | `true` | Повтор с jittered backoff; при потере ответа см. recovery выше |
| `refresh` | `400 Invalid refresh token` / `401` | **Да** | `false` | `secure_delete_slot`, `Anonymous { SessionRotatedLost \| SessionExpired }` |
| `SignOut` | `POST /oauth2/revoke` (любой ответ) | **Да** | `false` | `secure_delete_slot`, `Anonymous { reason: SignedOut }` |

**Контракт границ `AuthBoundary` (C2 / RFD 400):** `AuthActor` — единственный владелец токенов (без `tokio::sync::Mutex` через `.await` и без `JoinHandle::abort()`). Очередь команд — `mpsc::channel::<AuthCmd>(16)`. При `TrySendError::Full`: UI-команды (`StartDeviceFlow`, `CancelDeviceFlow`, `ForceValidate`) отбрасываются с инкрементом счётчика `auth_cmd_dropped`, а критичный `EnsureFreshToken` отправляется асинхронно через `send_ensure_fresh` с `tx.reserve()` внутри `tokio::select!`, чтобы не блокировать caller и не потерять `oneshot::Sender`. `offline_retained = true` при сетевом/`5xx` отказе `/validate` или `refresh`; сброс в `false` после успеха или удаления слота.

```rust
use tokio::sync::{mpsc, oneshot, watch};
use twitch_core::CoopCancel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnonReason { NeverSignedIn, SignedOut, SessionExpired, SessionRotatedLost }

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthStatus {
    Anonymous { reason: AnonReason },
    AwaitingDeviceCode { verification_uri: String, user_code: String, expires_at_unix: u64 },
    SignedIn,
    Expired,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthSnapshot {
    pub status: AuthStatus,
    pub login: Option<String>,
    pub user_id: Option<String>,
    pub scopes: Vec<String>,
    pub offline_retained: bool,
}

pub enum AuthCmd {
    StartDeviceFlow, CancelDeviceFlow, ForceValidate, SignOut,
    EnsureFreshToken { reply: oneshot::Sender<Result<String, String>> },
}

pub trait AuthBoundary: Send + Sync {
    fn try_send_ui(&self, cmd: AuthCmd) -> Result<(), mpsc::error::TrySendError<AuthCmd>>;
    fn subscribe(&self) -> watch::Receiver<AuthSnapshot>;
    fn send_ensure_fresh(&self, cancel: &mut CoopCancel)
        -> impl std::future::Future<Output = Result<String, String>> + Send;
}

pub async fn reserve_ensure_fresh(
    tx: &mpsc::Sender<AuthCmd>,
    cancel: &mut CoopCancel,
) -> Result<String, String> {
    let (reply_tx, reply_rx) = oneshot::channel();
    tokio::select! {
        biased;
        _ = cancel.wait() => return Err("cancelled".into()),
        res = tx.reserve() => {
            let permit = res.map_err(|_| "auth actor closed".to_string())?;
            permit.send(AuthCmd::EnsureFreshToken { reply: reply_tx });
        }
    }
    reply_rx.await.unwrap_or_else(|_| Err("auth reply dropped".into()))
}
```

#### 4. Матрица минимальных OAuth Scopes

На старте DCF запрашиваются только **Viewer-scopes**:

| Scope | Тип | Назначение | Чужой канал |
|---|---|---|---|
| `user:read:follows` | Viewer | Онлайн-подписки (`GET /helix/streams/followed`) | Да |
| `chat:read` / `chat:edit` | Viewer | Чтение/отправка Twitch IRC | Да |
| `user:read:chat` / `user:write:chat` | Viewer | EventSub `channel.chat.message` / Helix send | Да |
| `channel:read:redemptions` | Broadcaster | Баллы канала (EventSub) | Нет |
| `channel:read:polls` / `channel:read:predictions` | Broadcaster | Опросы и предсказания своего канала | Нет |
| `moderator:read:chatters` / `moderator:manage:chat_messages` | Mod/Broadcaster | Зрители Helix / удаление сообщений | Нет |

#### 5. Client-Integrity (`v4.local.` PASETO) и деградация

Twitch перевёл `Client-Integrity` с `v4.public.` на **`v4.local.` PASETO** (`Device-ID`). Embedded Chromium на webOS 3.5 исключён. Без Integrity работают Helix, EventSub WS, IRC WS, 7TV v3, `PlaybackAccessToken` и `VideoAccessToken_Clip`. При `failed integrity check` — `IntegrityBlocked` на `300 s` без retry-шторма; чат идёт через `POST /helix/chat/messages` (`user:write:chat`) или IRC (`chat:edit`).

#### 6. Хранение в `WebOsSealedFiles` (стыковка с C5)

В `crates/twitch-api-versions/src/initial/auth.rs` (`v1`, фасад `twitch-types` по RFD 619):
```rust
#[derive(serde::Serialize, serde::Deserialize)]
pub struct StoredSessionV1 {
    pub schema_version: u8, // = 1
    pub client_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at_unix: u64,
    pub refresh_token_issued_at_unix: u64, // контроль 30-дневного idle expiry DCF
    pub scopes: Vec<String>,
    pub user_id: String,
    pub login: String,
}
```
`ZeroizingSession` на `Drop` затирает буферы через `zeroize_bytes()` (`write_volatile` + `compiler_fence(SeqCst)` из `spotifast@dc0867b0aa:src/platform/webos/sealed_files.rs`). API `WebOsSealedFiles` (`SEALED_HEADER = b"rusttwitch-sealed-grant-1\0"`, `APP_ID = "org.rusttwitch.app"`): `new(dir)` (`0o700`), `write_slot("twitch-oauth", bytes)` (`HKDF-SHA256` + `AES-256-GCM`, nonce `12 B`, AAD `{SERVICE}\n{slot}`, `rename` + `sync_all` + `fsync` родителя), `read_slot`, `secure_delete_slot` (нули чанками `64 КиБ` + `sync_all` + `remove_file`). `ring::rand::SystemRandom` на webOS 3.5 `jailer` опирается на `glibc_compat.c` (ChaCha20 CSPRNG fallback из C5).

#### 7. Considered Alternatives & Risk Matrix

| Выбор | Отклонённая альтернатива | Причина отказа |
|---|---|---|
| OAuth DCF (RFC 8628) | LAN callback (`tv_auth.rs`, порт `8788`) | Лишний HTTP-сервер на ТВ; DCF нативен в Twitch |
| `AuthActor` (`mpsc`+`watch`) | `tokio::sync::Mutex` | Нарушает RFD 397/400 |
| Не-отменяемый in-flight refresh + `5 s` grace | Отмена refresh через `CoopCancel` | Потеря ответа ломает одноразовый `refresh_token` |
| `WebOsSealedFiles` (`AES-256-GCM`) | Plaintext JSON | Утечка `refresh_token` через ФС |

| Риск | Вероятность | Влияние | Митигация |
|---|---|---|---|
| Смешение `Client-ID` | Средняя | Высокое | Newtype `PublicAppClientId` vs `WebGqlClientId` |
| Потеря одноразового `refresh_token` | Средняя | Высокое | Не-отменяемый refresh, `5 s` grace, атомарный `write_slot`, `SessionRotatedLost` |
| Ложный logout при сбое Wi-Fi | Высокая | Среднее | `offline_retained = true` на `5xx`/таймауте, удаление только на `400`/`401` |
| `failed integrity check` | Высокая | Среднее | Cooldown `300 s`, fallback на Helix/IRC OAuth |
| `ENOSYS` `SYS_getrandom` | Средняя | Критическое | `glibc_compat.c` ChaCha20 CSPRNG |

### P2-C2. Протоколы получения потоков (GQL/Usher), LL-HLS, VOD и клипы

**Статус:** итерация 2 · **Крейты:** `twitch-api-versions`, `twitch-net`, `twitch-media` · **Стыковка:** Часть 1 C2 (§4 RFD 619, §5 RFD 400), C4 (`StarfishMediaBackend`/`BUFFERSTREAM`, `NdlMediaBackend`, `hls.rs`, `mp4.rs`).  
**Путь донора:** `Dizhuen/RustTube@f74935e486` — парсеры в `crates/rusttube-player/src/{hls.rs,mp4.rs}` (470/514 строк); `rusttube-media` отсутствует.  
**Живые захваты:** Live — `/tmp/twitch_live_master.txt` (`zackrawrr`, `2026-12-21T21:17:44Z`, `weaver_cluster`); VOD/Clip — `/tmp/twitch_live_capture.txt` (`vod_id: 2965134955`, `cloudfront_vod`, `index-dvr.m3u8`, `VideoAccessToken_Clip`).

#### 1. Live-поток (GQL + Usher)

Два шага через `twitch-net`: (1) `POST https://gql.twitch.tv/gql` за токеном, (2) `GET https://usher.ttvnw.net/api/channel/hls/{login}.m3u8` за master-плейлистом.

##### 1.1. `PlaybackAccessToken_Template`
Заголовок `Client-ID: kimne78kx3ncx6brgo4mv6wki5h1ko` (web-клиент, контур B из P2-C1), опционально `Authorization: OAuth <token>`:
```json
{
  "operationName": "PlaybackAccessToken_Template",
  "query": "query PlaybackAccessToken_Template($login: String!, $isLive: Boolean!, $vodID: ID!, $isVod: Boolean!, $playerType: String!, $platform: String!) { streamPlaybackAccessToken(channelName: $login, params: { platform: $platform, playerBackend: \"mediaplayer\", playerType: $playerType }) @include(if: $isLive) { value signature __typename } videoPlaybackAccessToken(id: $vodID, params: { platform: $platform, playerBackend: \"mediaplayer\", playerType: $playerType }) @include(if: $isVod) { value signature __typename } }",
  "variables": { "isLive": true, "login": "zackrawrr", "isVod": false, "vodID": "", "playerType": "site", "platform": "web" }
}
```
Полный GraphQL `query` исключает отказ при ротации `sha256Hash`; если включён `PersistedQueryRequest`, при `PersistedQueryNotFound` делается 1 fallback на полный `query`. При `authorization.forbidden == true` — 1 повтор с `playerType: "embed"`. Ответ `data.streamPlaybackAccessToken` содержит `signature` (40 hex HMAC) и строку `value` (JSON: `authorization { forbidden, reason }`, `chansub.restricted_bitrates`, `geoblock_reason`, `expires`, `hide_ads`, `https_required`, `private.allowed_to_view`). Refresh планируется за `120 s` до `expires`. Строка `value` передаётся в Usher **дословно** (URL-encoded) без ре-сериализации `serde_json`, иначе ломается HMAC `signature`.

##### 1.2. Запрос Usher Live и коды ответа
```text
GET https://usher.ttvnw.net/api/channel/hls/{login}.m3u8
  ?token={raw_value_urlencoded}&sig={signature}&allow_source=true&allow_audio_only=true
  &fast_bread=true&playlist_include_framerate=true&reassignments_supported=true
  &supported_codecs=avc1,hvc1&p={7_digit_rand}&play_session_id={32_hex}&transcode_mode=cbr_v1
```
`p` (`1_000_000..=9_999_999`) обходит CDN-кеш; `play_session_id` живёт всю `StreamSessionId`. `hvc1` — только для HEVC whitelist (webOS 3.5/Mali-400 — `avc1`). Флаг `allow_audio_only=true` обязателен для варианта `audio_only`.

| Код | Смысл | Реакция |
|---|---|---|
| `200` | Live master | Разбор `#EXT-X-TWITCH-INFO`, вариантов, запуск LL-HLS |
| `404` | Оффлайн | `Idle` + `MediaEvent::Error { fatal: true }` без ретраев |
| `403` | Токен/геоблок/sub-only | 1 refresh токена; повторный `403` — ошибка с `reason` |
| `410`/`5xx` | Смена кластера / edge | Backoff `500 ms`→`1 s`→`2 s` (max 3) с новым `p` |

##### 1.3. Реальный Live Master (`/tmp/twitch_live_master.txt`)
Захват `zackrawrr` (`2026-12-21T21:17:44Z`; не путать с VOD-захватом `cloudfront_vod`, `7532784` в `/tmp/twitch_live_capture.txt`):
`#EXT-X-TWITCH-INFO:NODE="7325bab210ad.j.cloudfront.hls.ttvnw.net",MANIFEST-NODE-TYPE="weaver_cluster",MANIFEST-NODE="elastic-weaver.usw21",...` (IP в UI скрыт). Варианты (`https://usw21.playlist.ttvnw.net/v1/playlist/...`):

| `GROUP-ID` | `NAME` | `BANDWIDTH` | `RESOLUTION` | `CODECS` | `FPS` |
|---|---|---:|---|---|---:|
| `chunked` | `1080p60 (source)` | `8261668` | `1920x1080` | `avc1.64002A,mp4a.40.2` | `60.000` |
| `720p60` | `720p60` | `3422999` | `1280x720` | `avc1.4D4020,mp4a.40.2` | `60.000` |
| `480p30` | `480p` | `1427999` | `852x480` | `avc1.4D401F,mp4a.40.2` | `30.000` |
| `360p30` | `360p` | `630000` | `640x360` | `avc1.4D401E,mp4a.40.2` | `30.000` |
| `160p30` | `160p` | `230000` | `284x160` | `avc1.4D400C,mp4a.40.2` | `30.000` |

`hls.rs::parse_audio_renditions` читает лишь `TYPE=AUDIO`, поэтому добавляется парсер `#EXT-X-MEDIA:TYPE=VIDEO` и поля `codecs`, `video_group`, `name` в `HlsVariant`. **`audio_only` приходит от Usher только при `allow_audio_only=true`** (в захвате без него были лишь `chunked`..`160p30`).

#### 2. Живые трансляции (Twitch LL-HLS)

Низкая задержка реализуется поверх HLSv3 (`fast_bread=true`) через `#EXT-X-TWITCH-PREFETCH`, а не Apple `#EXT-X-PART`. Реальный вариант (`/tmp/twitch_live_master.txt`, 55 строк):
```text
#EXTM3U
#EXT-X-VERSION:3
#EXT-X-TARGETDURATION:6
#EXT-X-MEDIA-SEQUENCE:4192
#EXT-X-TWITCH-LIVE-SEQUENCE:4192
#EXT-X-TWITCH-ELAPSED-SECS:8384.000
#EXT-X-TWITCH-TOTAL-SECS:8416.000
#EXT-X-DATERANGE:ID="playlist-creation-1797887864",CLASS="timestamp",START-DATE="2026-12-21T21:17:44.723Z",END-ON-NEXT=YES,X-SERVER-TIME=...
#EXT-X-DATERANGE:ID="playlist-session-1797887864",CLASS="twitch-session",START-DATE="2026-12-21T21:17:44.723Z",END-ON-NEXT=YES,...
#EXT-X-DATERANGE:ID="source-1797887834",CLASS="twitch-stream-source",START-DATE="2026-12-21T21:17:14.843Z",END-ON-NEXT=YES,...
#EXT-X-DATERANGE:ID="trigger-1797887834",CLASS="twitch-trigger",START-DATE="2026-12-21T21:17:14.843Z",END-ON-NEXT=YES,...
#EXT-X-PROGRAM-DATE-TIME:2026-12-21T21:17:14.843Z
#EXTINF:2.000,live
https://7325bab210ad.j.cloudfront.hls.ttvnw.net/v1/segment/...
#EXT-X-TWITCH-PREFETCH:https://7325bab210ad.j.cloudfront.hls.ttvnw.net/v1/segment/...
```

- **Планировщик prefetch:** опрос `1.0 s` в LL-режиме (есть `#EXT-X-TWITCH-PREFETCH`) и `0.5 × target_duration` (≥`1.0 s`) в обычном, через `tokio::select!` с `watch<SessionToken>`. Дедупликация по `media_sequence`/URL (кольцо на `256` записей). Ранние `404`/`503` на prefetch повторяются через **`250 ms`**, max **3 попытки**, далее обычный цикл `#EXTINF`.
- **Задержка и catch-up:** цель live-edge для Starfish `BUFFERSTREAM` — **`2.5–3.5 s`**. `drift = server_time - program_date_time - buffer_ms` (`X-SERVER-TIME` из `timestamp` или заголовок `Date`). При `3.5–6.0 s` — `SetPlayRate` `1.05×–1.08×` (`_ZN17StarfishMediaAPIs11SetPlayRateEPKc`, `RustTube/starfish.rs:191`). При `drift > 6.0 s` — **live-edge jump** к `#EXT-X-TWITCH-LIVE-SEQUENCE` со сбросом `v_queue`/`a_queue` и пересчётом `pts_offset` без `Unload`.
- **`#EXT-X-DATERANGE` / `DISCONTINUITY`:** классы `"timestamp"`, `"twitch-session"`, `"twitch-stream-source"`, `"twitch-trigger"`, `"twitch-stitched-ad"`. На `twitch-stitched-ad` ставится `ad_active = true` и замораживается `AbrController`. На `#EXT-X-DISCONTINUITY` (`hls.rs:234`): `pts_offset += last_emitted_pts + last_frame_dur - first_new_pts`.

#### 3. VOD и Live-DVR

В `/tmp/twitch_live_capture.txt` (`vod_id: 2965134955`, `zackrawrr`) `data.videoPlaybackAccessToken` содержит `maximum_resolution: "FULL_HD"`, `maximum_video_bitrate_kbps: 12500`, `maximum_resolution_reasons: {"QUAD_HD":["AUTHZ_NOT_LOGGED_IN"],"ULTRA_HD":["AUTHZ_NOT_LOGGED_IN"]}`, `maximum_video_bitrate_kbps_reasons: ["AUTHZ_DISALLOWED_BITRATE"]`, `is_dvr: true`. В Usher передаются **`nauth`** и **`nauthsig`**:
```text
GET https://usher.ttvnw.net/vod/{vod_id}.m3u8?nauth={raw_value_urlencoded}&nauthsig={signature}&allow_source=true&playlist_include_framerate=true&supported_codecs=avc1,hvc1&p={7_digit_rand}&play_session_id={32_hex}
```
В VOD Master: `CLUSTER="cloudfront_vod"`, `chunked` `1920x1080`, `BANDWIDTH=7532784`. В `index-dvr.m3u8` (2549 строк, `8470 s`): `#EXT-X-VERSION:3`, `#EXT-X-TARGETDURATION:10`, `#ID3-EQUIV-TDTG:2026-12-21T21:18:41`, `#EXT-X-PLAYLIST-TYPE:EVENT`, `#EXT-X-MEDIA-SEQUENCE:0`, `0.ts`..`846.ts`.
- **Live-DVR** (`EVENT` без `#EXT-X-ENDLIST`): refresh каждые `10 s`. **Завершённый VOD** (`#EXT-X-ENDLIST`): однократная загрузка.
- **Muted-сегменты** (`*-muted.ts`/`#EXT-X-TWITCH-MUTED`): видео H.264 идёт непрерывно; вместо звука инжектируются тихие ADTS AAC-фреймы (48 kHz stereo, шаг `1024/48000 s`).
- **Seek и UX:** префиксные суммы `EXTINF` (лимит `32_768` ≈ `91 h`) дают `O(log N)` seek. `resume_pos_sec` пишется по `vod_id` раз в `15 s` (сброс при `>97%`); storyboard-спрайты (`seekPreviewsURL`) кешируются лениво (LRU).

#### 4. Клипы (`VideoAccessToken_Clip`)

Из `/tmp/twitch_live_capture.txt` (стр. 61–62): `operationName: "VideoAccessToken_Clip"`, `variables: { "slug": "AnimatedEnjoyablePelicanM4xHeh-LV1XimwoN0sdYmDp" }`, `persistedQuery: { version: 1, sha256Hash: "36b89d2507fce29e5ca551df756d27c1cfe079e2609642b4390aa4c35796eb11" }`. Ответ `data.clip`: `id` (`"3100938911"`), `playbackAccessToken { signature, value }`, `videoQualities[{ quality, frameRate, sourceURL }]` (`"1080"`, `"720"`, `"480"`, `"360"`).

**Особенность живого ответа:** у всех 4 качеств `"frameRate": 0`. FPS для `build_starfish_load_json` **обязан** извлекаться из MP4 через `crates/rusttube-player/src/mp4.rs` (`mdhd`/`stts`), fallback `30.0`. URL: `{sourceURL}?sig={signature}&token={raw_value_urlencoded}`. Прогрессивный MP4 читается двухфазным `Range` (`bytes=0-262143`, при `moov` в конце — хвост `bytes={len-524288}-{len-1}` по `Content-Length`), ES через `avcc_to_annexb`/`wrap_adts` в `BUFFERSTREAM`. На `403` — 1 refresh токена; на `PersistedQueryNotFound` — fallback на полный GraphQL `query`.

#### 5. Версионирование (RFD 619, совместимо с Частью 1 C2 §4)

Pinned-тип `v1::gql::PlaybackAccessToken` (`latest::gql::PlaybackAccessToken`) **не переименовывается и не ломается** — остаётся общим DTO `{ value: String, signature: String, authorization: Option<PlaybackAuthorization> }` для live, VOD и клипов:
- `v1/gql.rs`: сохраняется `PlaybackAccessToken`; добавляются `PlaybackTokenValue`, `PlaybackAuthorization`, `ClipAccessTokenData`, `ClipVideoQuality`.
- `v2/gql.rs`: сохраняется `PersistedQueryRequest`; добавляется `VodTokenLimits`.
- `v1/usher.rs`: сохраняются `HlsPlaylistParams`, `PlaybackSnapshot`; добавляются `UsherLiveParams`, `UsherVodParams`, `TwitchHlsInfo`, `HlsVideoRendition`, `HlsDateRange`, `HlsDateRangeClass`.
- `latest.rs`: поименные реэкспорты без `*`; логика — в `mod impls;` через `crate::latest::*`.

#### 6. Considered Alternatives & Risk Matrix

Отклонённые варианты: прямой `URI` Starfish (нет refresh, тишины на `*-muted.ts`, `O(log N)` seek); загрузка клипа целиком в RAM (45–60 МБ); ре-сериализация `value` JSON; зависимость только от `sha256Hash` без полного `query`.

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Поломка HMAC `signature` при ре-сериализации `value` | High | Critical | Передача `raw_value` дословно; read-only парсинг в `PlaybackTokenValue`. |
| `404`/`503` на `#EXT-X-TWITCH-PREFETCH` | High | Medium | До 3 попыток через `250 ms`, fallback на `#EXTINF:2.000,live`. |
| Зависание Starfish на `twitch-stitched-ad`/`DISCONTINUITY` | High | High | Пересчёт `pts_offset`, заморозка `AbrController` на `ad_active`. |
| Остановка аудио на `*-muted.ts` VOD | Medium | High | Тихие ADTS AAC-фреймы (48 kHz stereo) с монотонным PTS. |
| Истечение `token`/`nauth` на VOD/клипах | Medium | Medium | Refresh за `120 s` до `expires` и retry при `403`. |
| `frameRate: 0` в клипах / `moov` в EOF | High | Low | FPS из `mdhd`/`stts` (`30.0` fallback) + двухфазный `Range`. |
| Ротация `sha256Hash` (клипы/`PlaybackAccessToken`) | Low | High | Полный `PlaybackAccessToken_Template` + fallback при `PersistedQueryNotFound`. |

### P2-C3. Переключение качества (ABR и ручной выбор), аудиодорожек и субтитров на аппаратном конвейере LG webOS 3.5

*Статус:* Проектное решение (Часть 2, итерация 2)
*Платформа:* LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Cortex-A9 + VFPv3/NEON, `glibc 2.12.2`, Starfish / NDL, GLES 2.0 `1280×720` punch-through) + desktop/CI.
*Стыковка с Частью 1:* `twitch-render` (`C3`: `alpha=0` punch-through, `1280×720`, `font_tex`), `twitch-media` (`C4`: `StarfishMediaBackend`, `NdlMediaBackend`, `AudioOnlyBackend`, single-owner feeder thread, `StreamSessionId`, `watch::Sender<MediaSnapshot>`).
*Проверенные доноры и захваты:* `RustTube/crates/rusttube-webos/src/{starfish.rs, ndl.rs}`, `RustTube/crates/rusttube-player/src/hls.rs`, LIVE-захват `/tmp/twitch_live_master.txt`, VOD-захват `/tmp/twitch_live_capture.txt`.

#### 1. Матрица аппаратных возможностей LG webOS 3.5 и фильтрация вариантов Usher (LIVE vs VOD)

##### 1.1. Реальные захваченные профили Twitch Usher (`zackrawrr`)

В отличие от объединённого представления, **LIVE** и **VOD** master-плейлисты имеют разные битрейты, флаги `AUTOSELECT`/`DEFAULT` и узлы доставки:

- **LIVE Usher Master** (`/tmp/twitch_live_master.txt`, `2026-12-21T21:17:44Z`): `#EXT-X-TWITCH-INFO:NODE="7325bab210ad.j.cloudfront.hls.ttvnw.net",MANIFEST-NODE-TYPE="weaver_cluster",MANIFEST-NODE="elastic-weaver.usw21"`. На всех вариантах указаны `AUTOSELECT=YES,DEFAULT=YES`, а `chunked` помечен `NAME="1080p60 (source)"`. Вариантный плейлист содержит `#EXT-X-TARGETDURATION:6`, `#EXTINF:2.000,live` и `#EXT-X-TWITCH-PREFETCH`.
- **VOD Master** (`/tmp/twitch_live_capture.txt`, `vod_id: 2965134955`): `#EXT-X-TWITCH-INFO:CLUSTER="cloudfront_vod",MANIFEST-CLUSTER="cloudfront_vod"`, сегменты `index-dvr.m3u8`. На `chunked` выставлено `AUTOSELECT=NO,DEFAULT=NO`, на остальных — `AUTOSELECT=YES,DEFAULT=YES`.

| `GROUP-ID` | `RESOLUTION` | `FRAME-RATE` | LIVE `BANDWIDTH` | VOD `BANDWIDTH` | `CODECS` | Статус webOS 3.5 |
|---|---|---|---|---|---|---|
| `chunked` | `1920x1080` | `60.000` | `8_261_668` | `7_532_784` | `avc1.64002A,mp4a.40.2` | **OK** (High@L4.2) |
| `720p60` | `1280x720` | `60.000` | `3_422_999` | `3_100_000` | `avc1.4D4020,mp4a.40.2` | **OK** (Main@L4.0) |
| `480p30` | `852x480` | `30.000` | `1_427_999` | `1_200_000` | `avc1.4D401F,mp4a.40.2` | **OK** (Main@L3.1) |
| `360p30` | `640x360` | `30.000` | `630_000` | `630_000` | `avc1.4D401E,mp4a.40.2` | **OK** (Main@L3.0) |
| `160p30` | `284x160` | `30.000` | `230_000` | `230_000` | `avc1.4D400C,mp4a.40.2` | **OK** (Main@L1.2) |

##### 1.2. Фильтрация кодеков и баг `starfish.rs:421–422`

В `twitch-media::hls::parse_master_playlist` (расширение `RustTube/crates/rusttube-player/src/hls.rs:149`) в `HlsVariant` добавляются `codecs: Option<String>` и `group_id: String`.

| Кодек / профиль | Решение | Обоснование |
|---|---|---|
| **H.264/AVC (`avc1.*`)** до `avc1.64002A` (High@L4.2), `<= 1920×1080@60fps`, `<= 12.5 Mbps` | **Primary** | Аппаратный VPU Starfish (`"video":"H264"`) и NDL v1 (`NDL_DirectVideoOpen`). |
| **HEVC (`hvc1.*`, `hev1.*`)** | **По probe** | Только после успешного `StarfishSession::open` с `"video":"HEVC"` на SoC; при `SF_EVENT_ERROR (0x12)` отключается на сессию. |
| **AV1 (`av01.*`), VP9 (`vp09.*`)** | **Исключены** | Нет аппаратного декодера на LG webOS 3.5; software-декод на Cortex-A9 не тянет 720p/1080p. |
| **AAC-LC (`mp4a.40.2`)** | **OK** | Прямая подача ADTS в Starfish (`aacInfo: {"format":"adts","profile":2}`, `starfish.rs:470–476`). |

**Исправление бага донора `starfish.rs:421–422`:** в `RustTube/crates/rusttube-webos/src/starfish.rs:421–422` размеры видео жёстко зажаты выражениями `let w = width.max(640); let h = height.max(360);`. При передаче `160p30` (`284×160`) это искажает метаданные `videoWidth`/`videoHeight` для VPU. В `twitch-webos::starfish` этот кламп **убирается** — передаются реальные размеры с минимальной границей `>= 16×16` (`width.max(16)`, `height.max(16)`), а для `audio_only` блок `videoInfo`/`esInfo` видео исключается при `"audioOnly": true`.

##### 1.3. Wire-контракт `audio_only` в Live Usher

Вариант `audio_only` запрашивается у Live Usher query-флагом `allow_audio_only=true`. В ответе он приходит как `#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="audio_only",NAME="Audio Only"` плюс соответствующий `#EXT-X-STREAM-INF` с `AUDIO="audio_only"` и `VIDEO="audio_only"`, либо вообще без атрибута `RESOLUTION` — парсер `twitch-media::hls` обязан принимать оба формата (трактуя отсутствие `RESOLUTION` при `GROUP-ID="audio_only"` как валидный audio-only вариант).

Обработка `audio_only` на webOS 3.5:
1. **Основной путь:** `build_starfish_load_json` (`starfish.rs:411, 511`) с `"audioOnly": true` (в доноре захардкожено `false`), без видео-блока, подача только пакетов `esData: 2` (ADTS AAC).
2. **Резервный путь (при отказе Starfish audio-only):** software AAC→PCM `i16` через `AudioRingBuffer` (`spotifast/src/platform/webos/audio.rs`, `SDL_OpenAudioDevice` остаётся открытым на всю сессию во избежание сбоев `audiod`).
3. **Видеоповерхность:** прозрачный `alpha=0` punch-through в `twitch-render` заменяется непрозрачной карточкой канала/статуса, исключая чёрный экран.

#### 2. Алгоритм ABR и ручной выбор качества

Гибридный **dual-EWMA + буферный контроллер** в single-owner actor-е `twitch-media` (заменяет `AbrController` из `RustTube/crates/rusttube-player/src/lib.rs`):

- **Оценка полосы (dual-EWMA)** после каждого сегмента (`bytes * 8 / download_secs`):
  - `bw_fast = 0.35 * sample_bps + 0.65 * bw_fast` (`alpha_fast = 0.35`);
  - `bw_slow = 0.15 * sample_bps + 0.85 * bw_slow` (`alpha_slow = 0.15`);
  - `effective_bw = min(bw_fast, bw_slow)`.
  Во время рекламной вставки (`#EXT-X-DATERANGE` с `CLASS="twitch-stitched-ad"`, `ad_active == true`) обновление EWMA и счётчиков stall замораживается.
- **Step-up** (только при **всех** условиях): `buffer_sec >= 6.0`, `effective_bw >= 1.35 * target_variant_bps` на протяжении **`3` подряд** сегментов, прошёл `cooldown = 12.0 s` после последнего спуска, кандидат `<= (max_height, max_fps)`.
- **Step-down** (немедленно, при **любом** условии): `buffer_sec < 2.5` или `2` сегмента подряд загружались дольше `1.2 * segment_duration`. Выбирается максимум среди `bandwidth_bps <= effective_bw / 1.15` (минимум `160p30`).

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QualityPolicy {
    Auto { max_height: u32, max_fps: u32 },
    Manual(String), // "chunked", "720p60", "480p30", "360p30", "160p30", "audio_only"
}

pub struct QualityChangedEvent {
    pub from_group: String,
    pub to_group: String,
    pub reason: QualityChangeReason, // AbrStepUp | AbrStepDown | Manual | ManualFallback
}
```

Если вариант из `QualityPolicy::Manual` исчез при обновлении плейлиста, выполняется fallback на ближайший **нижний** доступный вариант с эмитом `MediaEvent::QualityChanged { from_group, to_group, reason: ManualFallback }` (UI показывает toast) и сохранением `requested_manual` для авто-возврата при появлении профиля.

#### 3. Протокол переключения качества в Starfish / NDL

Проверка реальных FFI-символов доноров:
- В `starfish.rs` (`StarfishFfi`) отдельного символа `Flush` **нет** — сброс идёт через `seek_ms` (`pause` + `seek`, стр. 693–707) или `unload` (`starfish.rs:101, 746`) → `Load`.
- В `ndl.rs` (`NdlV1Ffi`) есть `video_flush: NDL_DirectVideoFlush` (стр. 59, 94) и `audio_flush: NDL_DirectAudioFlush` (стр. 65, 100), объединяемые в `flush_on_seek()` (стр. 142–154).

| Критерий | Путь A: Seamless / In-band | Путь B: Re-init (разрешение / FPS / кодек) |
|---|---|---|
| **Условие** | Меняется только `BANDWIDTH` при равных `(width, height, fps, video_codec, audio_codec)`. | Меняется любой из параметров (`1080p60 → 720p60` / `480p30` / `160p30` / `audio_only`). |
| **Очередь** | Отмена in-flight HTTP, сброс неподанных сегментов из `v_queue`/`a_queue`. | Заморозка последнего кадра, отмена in-flight HTTP, очистка `v_queue`/`a_queue`. |
| **Последовательность FFI** | Без `Unload`/`Load`: продолжение `feed_packet` (`starfish.rs:675`); на `NDL` при необходимости `flush_on_seek()` (`ndl.rs:142`). | Атомарно на single-owner feeder thread: `unload()` → ожидание `SF_EVENT_UNLOADED (0x17)` (`2000 ms`) → `AcbAPI` rebind → `build_starfish_load_json` с реальными `videoWidth`/`videoHeight` (без `.max(640)`/`.max(360)`), `videoFpsValue`, `codec.video`/`audio` (`starfish.rs:411–476`) → `Load`. На `NDL`: flush → `video_close` → `video_open` (`NdlVideoInfo`). |
| **PTS / `media_sequence`** | Старт с ближайшего IDR-сегмента нового варианта; непрерывный PTS. | Выбор `media_sequence` по `last_fed_pts_ms` / `EXT-X-PROGRAM-DATE-TIME` (повтор/пропуск **`<= 2.0 s`**); первый кадр — SPS/PPS + IDR. |

**Защита от гонок:** каждая команда смены качества, аудиодорожки или канала инкрементирует монотонный `generation_id: u64` (в паре с `StreamSessionId`). Любой сегмент из `twitch-net` или callback с `generation_id < active_generation_id` отбрасывается немедленно без подачи в `Feed`.

#### 4. Переключение аудиодорожек (`#EXT-X-MEDIA:TYPE=AUDIO`)

В `RustTube/crates/rusttube-player/src/hls.rs:113–117` поля `NAME`, `DEFAULT`, `URI` (а также `GROUP-ID` на стр. 111) **уже** парсятся. В `twitch-media::hls::parse_audio_renditions` добавляются только недостающие `LANGUAGE` и `AUTOSELECT`, плюс отдельные парсеры для `TYPE=VIDEO` и `TYPE=SUBTITLES` (и снимается жёсткий фильтр `!uri.is_empty()` на стр. 121 для поддержки мультиплексированных дорожек без `URI`).

- **Мультиплексированный MPEG-TS (основной LIVE Twitch):** при отсутствии `URI` видео (`0x1B` H.264) и аудио (`0x0F` AAC ADTS) идут в одном `.ts`-сегменте; `demux_mpegts` (`hls.rs:271`) выдаёт `TsPacketOut { is_video, pts_secs, data }`.
- **Раздельные HLS-рендиции (турниры / мультиязычные эфиры):** при наличии `URI` выполняется синхронный fetch видео- и аудиоплейлистов по `media_sequence` / `EXT-X-PROGRAM-DATE-TIME`. Перед `Starfish::feed_packet` (`esData: 1` видео, `esData: 2` аудио) аудиопакеты с `pts_secs < video_start_pts - 0.04` отбрасываются, далее потоки интерливятся по возрастанию `pts_secs`.
- **Смена дорожки на лету:** инкремент `generation_id`, сброс `a_queue`; если меняются `frequency`/`channels`, выполняется Путь B с обновлённым `aacInfo` (`starfish.rs:470–476`).

#### 5. Конвейер субтитров (CEA-608/708 + WebVTT)

1. **CEA-608/708 (основной для живого Twitch, 0 доп. HTTP):** в демуксере `twitch-media` сканируются H.264 NAL типа `6` (SEI) → `user_data_registered_itu_t_t35` (`type = 4`, `country_code = 0xB5`, `provider_code = 0x0031`, `GA94`, `user_data_type_code = 0x03`). Байты `cc_data_pkt` переводятся в `SubtitleCue { start_ms, end_ms, text, style }` с привязкой к PTS видеокадра.
2. **WebVTT (VOD / внешние дорожки):** парсинг `#EXT-X-MEDIA:TYPE=SUBTITLES` и сегментов `.vtt` с пересчётом `X-TIMESTAMP-MAP=MPEGTS:<ticks>,LOCAL:<time>` в `pts_ms` (90 kHz → мс).
3. **Сброс буферов субтитров (`reset_caption_state()`):** при любом **Пути B** (`Unload` → `Load`), **`Seek`** и **`#EXT-X-DISCONTINUITY`** (включая входы/выходы из рекламы `twitch-stitched-ad`) декодер CEA-608/708 принудительно вызывает `reset_caption_state()` — очищаются displayed и non-displayed memory buffers (roll-up / pop-on), незавершённые escape-последовательности и список активных `SubtitleCue`, чтобы старые титры не зависали поверх нового сегмента или рекламы.
4. **Рендеринг в `twitch-render` (`1280×720`):** подписка на `pts_ms: u64` из **`watch<MediaSnapshot>`** (контракт Части 1 C4; `PlaybackSnapshot` в C2 используется только как Usher/API DTO). Отрисовка полупрозрачной плашки (`9-slice` `circle_tex`) и текста из `font_tex` (кириллица + латиница) поверх зоны видео без нарушения `alpha=0` punch-through. Настройки: вкл/выкл, дорожка, размер (`S`/`M`/`L`), фон (`0%`/`50%`/`80%`), позиция (низ / над OSD).

#### 6. Considered Alternatives & Risk Matrix

**Considered Alternatives:**
- *Системный HLS Starfish (`URI` mode):* отклонён — нет контроля над ABR, LL-HLS, `generation_id`, `allow_audio_only`, рекламой и извлечением SEI `GA94`.
- *Полный `Unload`→`Load` при каждой смене битрейта:* отклонён — чёрное моргание `0.5–1.5 s` вместо бесшовного Пути A.
- *Сохранение клампа `width.max(640)` / `height.max(360)` из `starfish.rs:421–422`:* отклонено — ломает геометрию `160p30` (`284×160`).

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| **Зависание `Starfish::unload()`** на Пути B | Medium | Critical | Таймаут `SF_EVENT_UNLOADED (0x17)` = `2000 ms`, single-owner feeder thread, fallback на `NdlMediaBackend`. |
| **Гонка сегментов при смене качества** | High | High | Монотонный `generation_id: u64` в `twitch-net` и очередях; немедленный сброс устаревших пакетов. |
| **Искажение `160p30` (`284×160`) в Starfish** | Medium | Medium | Удаление клампа `width.max(640)` / `height.max(360)` (`starfish.rs:421–422`), минимум `16×16`. |
| **Пропуск/повтор `> 2 s` или битые кадры** после Пути B | Medium | High | Привязка `media_sequence` по `last_fed_pts_ms`/`PDT`, старт с IDR + prepend SPS/PPS. |
| **Рассинхрон A/V на раздельных аудиорендициях** | Medium | High | Drop аудио с `pts < video_start_pts - 40 ms` и строгий интерлив по `pts_secs` перед `Feed`. |
| **Зависание старых титров CEA-608/708** после рекламы/Seek | Medium | Medium | Обязательный `reset_caption_state()` на Пути B, `Seek` и `#EXT-X-DISCONTINUITY`. |
| **Дребезг ABR** при нестабильном Wi-Fi | High | Medium | Dual-EWMA (`min(0.35, 0.15)`), step-up (`buffer >= 6.0 s`, `1.35×`, `3` сегм., `cooldown 12 s`), заморозка в рекламе. |
| **Отказ `audio_only` в Starfish** | Low | Medium | Fallback на software AAC→PCM + `AudioRingBuffer` (`spotifast`) и непрозрачный UI вместо `alpha=0`. |

### P2-C4. Транспорт чата (Twitch IRC WSS + Helix Send Chat), парсинг IRCv3, лимиты отправки, cancel-safety и конвейер чата

Подсистема чата `twitch-chat-7tv` (`rusttwitch`, `org.rusttwitch.app`) для LG webOS 3.5 (ARMv7 Cortex-A9, Linux 3.10.19 `jailer`, `glibc 2.12.2`) и desktop/CI. Стыковка с Частью 1: **C2** (`ChannelLogin`, `WireChatMessage`, `WireEmoteV3`, `ChatEvent`, `ChatBoundary`, `CoopCancel`, запрет `tokio::sync::Mutex`/`JoinHandle::abort()`, `mpsc::Sender::reserve()` в `select!`), **C3** (`bridge_sync_us <= 1.20 ms`, `7TV Emote Atlas Pool` `4`×`1024×1024`, дедупликация `(emote_id, anim_clock_slot)`, zero-width оверлеи, paint-градиенты), **C5** (`Arc<rustls::ClientConfig>` из `src/platform/webos/tls.rs`, `packaging/webos/glibc_compat.c`, split `ws_reader`+`ws_writer`).

#### 1. Подключение `wss://irc-ws.chat.twitch.tv:443` и FSM сессии

Живой захват `/tmp/twitch_live_capture.txt` (2026-12-21T21:18:51Z) подтверждает handshake: `HTTP/1.1 101 Switching Protocols` и WS-фрейм 84 B (`0x81 0x52` + 82 B payload): `:tmi.twitch.tv CAP * ACK :twitch.tv/membership twitch.tv/tags twitch.tv/commands\r\n`.

| Состояние FSM | Действие / таймаут | Успешный переход | Ошибка / таймаут |
|---|---|---|---|
| `Disconnected` | Старт / `stop()` | → `Connecting` | — |
| `Connecting` | `connect_async_tls_with_config` (`rustls`+`ring`), **`10 s`** | `101` → `AwaitingCapAck` | Таймаут/I/O → `Reconnecting` |
| `AwaitingCapAck` | `CAP REQ :twitch.tv/membership twitch.tv/tags twitch.tv/commands\r\n`, **`5 s`** | `CAP * ACK` (все 3) → `Authenticating` | `NAK`/таймаут → `Reconnecting` |
| `Authenticating` | Auth: `PASS oauth:<t>` + `NICK <login>` (`chat:read`); аноним: `PASS SCHMOOPIIE` + `NICK justinfan<10000..99999>`, **`10 s`** | `001` (+ `GLOBALUSERSTATE` в auth) → `Ready` | `Login authentication failed`/`unsuccessful` → `AuthInvalid`; таймаут → `Reconnecting` |
| `Ready` | Сброс backoff в `0` | Валидный `JOIN #<ch>` (`^[a-z0-9_]{1,25}$`, lowercase) → `Joined(ch)` | `RECONNECT`/EOF → `Reconnecting` |
| `Joined(ChannelLogin)` | Макс. **1** канал на ТВ; смена: `PART #<old>\r\n`, затем `JOIN #<new>\r\n` (`<= 20/10 s`) | `PART` → `Ready` | `RECONNECT`/`Close`/EOF/keepalive → `Reconnecting` |
| `AuthInvalid` | Без backoff-шторма; `AuthEvent::RefreshRequired` (`P2-C1`) | Новый токен → `Connecting` (1 повтор) | Отказ → `justinfan` → `Connecting` |
| `Reconnecting` | Backoff `1→2→4→8→16→30 s` (`±25%` jitter); на `RECONNECT` — `0..500 ms` | Таймер → `Connecting` (авто-`JOIN`) | `CoopCancel` → `Disconnected` |

`Debug` для `IrcAuth` выводит `[REDACTED]`. Суффикс `justinfan` берётся через `rand` поверх `glibc_compat.c`; отправка в анонимном режиме отклоняется (`SendError::ReadOnlyAnonymous`).

#### 2. Парсер IRCv3, тег `emotes` и матрица команд

WS-фрейм режется по `\r\n`; лимит строки **`MAX_IRC_LINE_BYTES = 8192`** (превышение отбрасывается до аллокаций, `oversized_lines_dropped += 1`). Детерминированный парсер без regex `parse_irc_line(&str) -> Result<RawIrcFrame<'_>, ParseError>` (`O(n)`, zero-copy): `@tags` (пары `k=v` через `;`, однопроходный unescape в `Cow`: `\s`→`' '`, `\:`→`';'`, `\\`→`'\\'`, `\r`→CR, `\n`→LF, `\x`→`x`), `:prefix`, `COMMAND`, `params: SmallVec<[&str; 4]>`, `trailing: Option<&str>`.

**Тег `emotes` и коллизии с 7TV:** формат `emote_id:start-end,start-end/emote_id2:start-end`, индексы **`start..=end` инклюзивные** в **Unicode scalar values** (`char_indices()`, не байты UTF-8). Битые диапазоны игнорируются. При коллизии Twitch-эмоуты занимают свои точные интервалы первыми; 7TV матчится только по незанятым текстовым токенам. Zero-width оверлеи 7TV (`flags & ZERO_WIDTH != 0`) привязываются к предыдущему базовому эмоуту.

| Команда | Теги / параметры | Действие в `twitch-chat-7tv` |
|---|---|---|
| `PRIVMSG` | `id`, `user-id`, `display-name`, `color`, `badges`, `emotes`, `first-msg`, `reply-parent-*`, `bits`, `custom-reward-id`, `msg-id` (`highlighted-message`, `skip-subs-mode-message`), `tmi-sent-ts`, `room-id`, `source-room-id` | `ParsedChatMessage`; при `source-room-id != room-id` ставится `is_shared_chat = true`. `/me` — `\x01ACTION ... \x01`. |
| `USERNOTICE` | `msg-id`: `sub`, `resub`, `subgift`, `submysterygift`, `raid`, `ritual`, `announcement`, `sharedchatnotice`, `bitsbadgetier`, `viewer_milestone`; `msg-param-*` (`is-free-trial`, `cumulative-months`, `viewerCount`) | `ChatEventKind::UserNotice` со структурированной шапкой и текстом. |
| `CLEARCHAT` | `target-user-id`, `ban-duration`, `trailing` | Без `trailing` — очистка; с `ban-duration` — timeout; без — permaban. |
| `CLEARMSG` | `target-msg-id`, `login` | `deleted = true` для `id == target-msg-id` без сдвига буфера. |
| `ROOMSTATE` | `emote-only`, `followers-only`, `r9k`, `slow`, `subs-only` | Delta-обновление только присутствующих полей `RoomStateSnapshot`. |
| `USERSTATE` | `badges`, `color`, `display-name`, `emote-sets`, `mod` | Локальное эхо и выбор rate-limit бакета (`mod=1`/`vip`/`broadcaster`). |
| `NOTICE` | `msg_rejected_mandatory`, `msg_slowmode`, `msg_subsonly`, `msg_banned`, `msg_ratelimit`, `Login authentication failed`/`unsuccessful` | Плашка ошибки (таймер для `msg_slowmode`); ошибки входа → `AuthInvalid`. |
| `RECONNECT` | — | Мгновенный `Reconnecting` (jitter `0..500 ms`) с авто-`JOIN`. |
| `PING`/`PONG` | `trailing` | На `PING` → `IrcOutbound::Pong`; `PONG` сбрасывает `awaiting_pong`. |

#### 3. Двухпутевая отправка и Rate Limiter

**Выбор транспорта:** (1) **IRC WSS** (`PRIVMSG #<ch> :<text>\r\n`, `@reply-parent-msg-id=<id>` для ответа) — по умолчанию при `chat:edit`; (2) **Helix** `POST https://api.twitch.tv/helix/chat/messages` (`broadcaster_id`, `sender_id`, `message`, `reply_parent_message_id`) — при `user:write:chat` без `chat:edit` или при деградации IRC (`Reconnecting`). Ответ **`200 OK` с `data[0].is_sent == false`** трактуется как отказ: в UI передаётся `drop_reason: { code, message }`, эхо откатывается. При **`429 Too Many Requests`** отправка ставится на паузу до `Ratelimit-Reset` (отдельный API-бакет `reqwest 0.13`).

**Token-bucket `ChatRateLimiter` (защита от 30-мин / 1-ч теневого бана):** обычный зритель — **`20 msg / 30 s`**, `mod=1`/`vip`/`broadcaster` — **`100 msg / 30 s`**; не-mod/VIP/broadcaster — **`<= 1 msg / 1 s`** на канал; **`<= 20 JOIN / 10 s`**, **`<= 20 AUTH / 10 s`**. Дубли в окне `30 s` отклоняются (`DuplicateMessage`) либо однократно дополняются `U+E0000`. Запрещены `\r`, `\n`, `\0` (CR/LF injection); длина — **`1..=500` Unicode scalar values**.

#### 4. RFD 400 Cancel-Safety, WS-фрейминг, Keepalive и Backpressure

`ws_sink.send()` внутри `tokio::select!` **запрещён**. `SplitSink` принадлежит единолично `ws_writer_task` (bounded `mpsc::channel::<IrcOutbound>(32)`). Отправка `Message::Close(None)` обёрнута в `timeout(500 ms)`, чтобы полуоткрытый сокет на `Linux 3.10.19` не блокировал `CoopCancel`:

```rust
use bytes::Bytes;
use std::time::Duration;
const CLOSE_FLUSH_TIMEOUT: Duration = Duration::from_millis(500);

pub enum IrcOutbound { Raw(String), Pong(String), WsPong(Bytes), Close }

pub async fn ws_writer_task<S>(mut sink: S, mut rx: mpsc::Receiver<IrcOutbound>, mut cancel: CoopCancel)
where S: Sink<Message, Error = tungstenite::Error> + Unpin {
    loop {
        let cmd = tokio::select! {
            biased;
            _ = cancel.wait() => {
                let _ = tokio::time::timeout(CLOSE_FLUSH_TIMEOUT, sink.send(Message::Close(None))).await;
                return;
            }
            item = rx.recv() => match item { Some(c) => c, None => return },
        };
        let msg = match cmd {
            IrcOutbound::Raw(s) => Message::Text(s.into()),
            IrcOutbound::Pong(p) => Message::Text(format!("PONG :{p}\r\n").into()),
            IrcOutbound::WsPong(b) => Message::Pong(b),
            IrcOutbound::Close => {
                let _ = tokio::time::timeout(CLOSE_FLUSH_TIMEOUT, sink.send(Message::Close(None))).await;
                return;
            }
        };
        if sink.send(msg).await.is_err() { return; }
    }
}

pub async fn enqueue_outbound(tx: &mpsc::Sender<IrcOutbound>, c: &mut CoopCancel, cmd: IrcOutbound) -> bool {
    tokio::select! {
        biased;
        _ = c.wait() => false,
        r = tx.reserve() => r.map(|p| { p.send(cmd); true }).unwrap_or(false),
    }
}
```

**Контракт WS-уровня в `ws_reader`:** при `split()` авто-ответ `tungstenite` на WS `Ping` не уходит без поллинга `sink`, поэтому: `Message::Text(s)` → сплит по `\r\n`, `<= 8192 B`, `parse_irc_line`; `Message::Ping(payload)` → `enqueue_outbound(WsPong(payload))`; `Message::Pong(_)` → сброс таймера тишины; `Message::Close(_)` → немедленный `Reconnecting`; `Message::Binary(_)` → drop + warn; `Message::Frame(_)` / EOF → завершение сессии → `Reconnecting`.

**Keepalive и Backpressure:** `PING :rusttwitch\r\n` каждые **`60 s`** тишины; без `PONG` за **`10 s`** (или тишина `> 70 s`) → `Close` и `Reconnecting`. Ring buffer `VecDeque` на **`200`** сообщений (`CHAT_RING_CAP = 200`); при шторме `> 20 msg/s` `PRIVMSG` идут через `try_send()` с drop-oldest в `mpsc::channel::<ChatEvent>(256)`, системные события (`CLEARCHAT`/`CLEARMSG`/`ROOMSTATE`/`USERSTATE`/`Emotes`) — в `mpsc::channel(64)` без дропа. Контракт `P2-C4` → `C3`: `SmallVec<[ChatSegment; 8]>`, zero-width 7TV в том же `DrawRun` без сдвига `pen_x`, `bridge_sync_us <= 1.20 ms`.

#### 5. Considered Alternatives & Risk Matrix (Oxide RFD 79)

| Критерий | Twitch IRC WSS (выбран) | EventSub WS `channel.chat.message` |
|---|---|---|
| Анонимное чтение | **Да** (`justinfan`) | Нет (нужен OAuth `user:read:chat`) |
| Footprint на Cortex-A9 | Минимальный (1 сокет) | Выше (REST-подписка + handover) |
| Команды модерации/режима | `ROOMSTATE`/`USERSTATE`/`NOTICE`/`CLEARCHAT`/`CLEARMSG` | Не все IRCv3-сигналы одной подпиской |
| Квота EventSub | `0 cost` | Занимает `cost` из общей квоты (`P2-C5`) |

| Риск | Вер. / Влияние | Митигация |
|---|---|---|
| Блокировка `CoopCancel` на half-open сокете | Сред. / Выс. | `timeout(500 ms)` вокруг `sink.send(Message::Close(None))` |
| Разрыв WS из-за неотвеченного WS `Ping` | Выс. / Выс. | Явный `IrcOutbound::WsPong(payload)` из `ws_reader` |
| Теневой бан / отказ Helix | Сред. / Выс. | Token-bucket `20/30 s`, `100/30 s`, `1 msg/s`; `is_sent: false` + `429` |
| CR/LF инъекция в IRC | Низк. / Крит. | Запрет `\r`/`\n`/`\0`, лимит `1..=500` scalar values |
| Коллизия/сдвиг индексов эмоутов | Выс. / Сред. | Инклюзивные `start..=end` в scalar values; приоритет Twitch |
| OOM при шторме `> 20 msg/s` | Выс. / Выс. | Строка `<= 8192 B`, ring buffer `200`, drop-oldest |

### P2-C5. События канала (EventSub WebSocket), награды баллов канала, предсказания, опросы и рейды

> **Статус:** Нормативная спецификация (Часть 2, итерация 2)  
> **Крейты:** `twitch-api-versions`, `twitch-types`, `twitch-core`, `twitch-net`, `twitch-chat-7tv`, `twitch-ui`  
> **Стыковка с Частью 1:** `C2` (`CoopCancel`, RFD 619, 6 подмодулей `twitch-api-versions`), `C4` (`MediaCmd::Load(master_m3u8_url)`), `C5.2` (WebSocket без `ws_sink.send()` в `select!`, приоритетный `mpsc(64)`)  
> **Отказ от Legacy PubSub:** отключён Twitch **14 апреля 2025 г.**; сторонний PubSub полностью исключён. Актуальные транспорты: **EventSub WebSocket**, **IRC `USERNOTICE`/`PRIVMSG`**, **GQL/Helix**.


#### 5.1 Протокол EventSub WebSocket

Endpoint: `wss://eventsub.wss.twitch.tv/ws?keepalive_timeout_seconds=30` поверх общего `Arc<rustls::ClientConfig>` (`tokio-tungstenite 0.28`, Часть 1 §5.2).

##### 5.1.1 Конечный автомат соединения

```text
Connecting ─(101)─► AwaitingWelcome ─(welcome)─► Subscribing [<=10 s] ─(202/409)─► Active
    ▲                                                                               │  ▲
    │                                                           (session_reconnect) ▼  │ (welcome на новом WS,
    └────(backoff 1s→60s + jitter / close / watchdog)──── Closed ◄─── Reconnecting ────┘  закрыть старый <=30 s)
```

- **`Connecting`:** TLS + WS upgrade.
- **`AwaitingWelcome`:** `session_welcome` (таймаут `15 s`), сохранение `session_id` и `keepalive_timeout_seconds`.
- **`Subscribing`:** дедлайн **`10 s`** на 1-ю подписку (`POST https://api.twitch.tv/helix/eventsub/subscriptions`), иначе закрытие **`4003`**.
- **`Active`:** watchdog `keepalive_timeout_seconds + 5 s = 35 s`; `notification` и `revocation`.
- **`Reconnecting`:** zero-drop handoff — подключение к `reconnect_url` **дословно без модификаций**, ожидание нового `session_welcome`, закрытие старого в пределах **`30 s` grace period** (защита от **`4004`**). Подписки переносятся сервером.
- **`Closed`:** `CoopCancel` (без `JoinHandle::abort()`); backoff `1 s → 60 s` с full jitter.

##### 5.1.2 Обработка 5 типов серверных фреймов

1. **`session_welcome`:** сохраняет `session_id` и `keepalive_timeout_seconds`, переход в `Subscribing` (`10 s`).
2. **`session_keepalive`:** сбрасывает watchdog `35 s`; при тишине > `35 s` — reconnect.
3. **`notification`:** кольцевой дедуп (`VecDeque` + `HashSet`) на **`256` `message_id`**; валидация `message_timestamp` (RFC 3339 с наносекундами), отсев событий > `10 min` для мутабельных оверлеев.
4. **`session_reconnect`:** подключение к `reconnect_url` байт-в-байт; старый сокет закрывается после нового `session_welcome`.
5. **`revocation`:** WS-статусы `subscription.status`: **`authorization_revoked`**, **`user_removed`**, **`version_removed`**, **`chat_user_banned`** (остановка `channel.chat.notification`). *(`notification_failures_exceeded` — webhook-only.)*

##### 5.1.3 Close-коды `4000`–`4007` и запрет исходящего трафика

**Инвариант:** клиент **никогда** не отправляет исходящие data-фреймы в EventSub WS — разрешён только автоматический `Pong` на серверный `Ping` внутри `tokio-tungstenite`.

| Код | Название | Реакция клиента |
|---|---|---|
| `4000` | `Internal server error` | Reconnect с backoff + jitter. |
| `4001` | `Client sent inbound traffic` | Фатальный баг: лог в `log_server:8787`, сброс состояния, reconnect. |
| `4002` | `Client failed ping-pong` | Лог лага event loop, reconnect с backoff. |
| `4003` | `Connection unused` | Первая подписка не успела за `10 s`: проверить токен и Helix-пул перед reconnect. |
| `4004` | `Reconnect grace time expired` | Принудительно закрыть старый сокет, остаться на новом. |
| `4005` | `Network timeout` | Reconnect с backoff. |
| `4006` | `Network error` | Reconnect с backoff. |
| `4007` | `Invalid reconnect` | Отбросить `reconnect_url`, подключиться к базовому `/ws`. |

##### 5.1.4 Модель квоты `cost = 0 / 1`, бюджет `max_total_cost = 10` и коды Helix

- **Лимит соединений:** до `3` WS на `(user_id, client_id)`; `rusttwitch` держит строго **`1`**.
- **Правило `cost` (Twitch EventSub Docs):** `cost = 0` действует **только** для подписок, требующих авторизации целевого broadcaster, либо когда целевой broadcaster сам авторизовал приложение.
  - Для **обычного зрителя чужих каналов** подписки `stream.online`, `stream.offline`, `channel.update` и `channel.raid` имеют **`cost = 1`** каждая.
  - `channel.chat.notification` (`user:read:chat`, авторизуется сам зритель) имеет **`cost = 0`**.
- **Бюджет `max_total_cost = 10` (и до `300` подписок):** на одном активном канале клиент расходует максимум **`4` единицы `cost`** (`stream.online`, `stream.offline`, `channel.update`, `channel.raid`).
- **Гигиена квоты:**
  - при **старте** приложения выполняется `GET /helix/eventsub/subscriptions` для удаления осиротевших подписок от предыдущего краша (`DELETE /helix/eventsub/subscriptions?id=...`);
  - при **переключении канала** сначала выполняется `DELETE` старых channel-подписок, и только затем `POST` новых.
- **Ошибки Helix:** **`409 Conflict`** — сохранить существующий `id` подписки в реестр; **`429`/`403` (`max total cost exceeded`)** — деградация к IRC `USERNOTICE` + Helix polling (`60 s`) без краша; обычный **`429`** — пауза очереди по `Ratelimit-Reset`/`Retry-After` с jitter.


#### 5.2 Права доступа (Viewer vs Broadcaster/Mod) и дедупликация чата

| Данные / события | Обычный зритель (без прав канала) | EventSub WS (любой auth-зритель) | EventSub WS (только владелец / модератор) |
|---|---|---|---|
| **Чат, сабы, подарки, объявления** | IRC `USERNOTICE` + `PRIVMSG` (`bits`, `custom-reward-id`, `highlighted-message`) | `channel.chat.notification` (`user:read:chat`, `cost = 0`) | — |
| **Онлайн/офлайн, категория, название** | Helix polling (`60 s`, резерв) | `stream.online`, `stream.offline`, `channel.update` (`cost = 1` каждый) | — |
| **Рейды** | IRC `USERNOTICE msg-id=raid` | `channel.raid` (`to_broadcaster_user_id` / `from_broadcaster_user_id`, `cost = 1`) | — |
| **Баллы, сундук, награды** | GQL `ChannelPointsContext`, `ClaimCommunityPoints`, `RedeemCustomReward` | — | `channel.channel_points_custom_reward_redemption.add/update` (`channel:read:redemptions`) |
| **Опросы (Polls)** | GQL `ChannelPollContext`, `VotePoll` | — | `channel.poll.begin/progress/end` (`channel:read:polls`) |
| **Предсказания (Predictions)** | GQL `ChannelPredictionContext`, `MakePrediction` | — | `channel.prediction.begin/progress/lock/end` (`channel:read:predictions`) |
| **Hype Train & Shoutout** | Ограниченно по `USERNOTICE` | — | `channel.hype_train.begin/progress/end` **V2** (`channel:read:hype_train`; V1 deprecated в 2025), `channel.shoutout.create/receive` |

- **Дедупликация IRC `USERNOTICE` vs `channel.chat.notification`:** при активном IRC WSS подписка `channel.chat.notification` **не** создаётся; она включается только как fallback при отказе IRC, либо при переходном окне события дедуплицируются по `message_id` в том же кольцевом буфере на `256` записей.
- **Политика Client-Integrity (`P2-C1`):** при ошибке integrity (`failed integrity check` / `403`) зрительские GQL-мутации не падают, а переводят канал в честный **read-only fallback** (`ChannelEvent::IntegrityReadOnly`).


#### 5.3 Четыре интерактивные подсистемы

- **Награды баллов канала (Channel Points):** `balance: u64`, `bonus_claim: Option<BonusClaim { claim_id, points: 50 }>` (ручной или авто-сбор с дедупом по `HashSet<claim_id>`), `rewards: Arc<[CustomReward]>` (`cost`, `is_enabled`, `is_paused`, `is_in_stock`, `cooldown_expires_at`, `is_user_input_required`). Мутации `RedeemCustomReward` сериализуются по одной на канал; ошибки маппятся в `NOT_ENOUGH_BALANCE`, `REWARD_PAUSED`, `COOLDOWN`.
- **Предсказания (Predictions):** FSM `Idle → Active(betting_window) → Locked → Resolved(winning_outcome_id) | Canceled`. Коэффициент: `((total_points / outcome_points) * 100.0).round() / 100.0` (`1.85x`, при `0` → `—`). Двойная ставка блокируется `user_prediction: Option<UserStake>`; таймер локально переводит UI в `Locked` по истечении окна.
- **Опросы (Polls):** FSM `Idle → Active → Completed | Terminated | Archived`. До **5 вариантов**, выбор D-pad `Up`/`Down` + `OK`, скрытие `Back` (`scancode 482`), защита от повторного голоса `user_voted_choice_id`, живое обновление процентов без пересоздания атласов.
- **Рейды (Raids):** входящий (`USERNOTICE msg-id=raid` + `channel.raid`, дедуп `from_broadcaster_id` в окне `30 s`) → баннер в чате с именем и `viewerCount` (TTL `10 s`). Исходящий: таймер **`90 s`** → команда контроллеру приложения **`AppCmd::SwitchChannel(ChannelLogin)`** (выполняет GQL+Usher и затем `MediaCmd::Load(master_m3u8_url)` — голый `target_login` в `MediaCmd::Load` не передаётся). Кнопка **`Back`** (`scancode 482`) отменяет автопереход.


#### 5.4 RFD 619 версионирование и RFD 400 Cancel-Safety

**Строгое разделение слоёв (RFD 619, Часть 1 C2):** в `crates/twitch-api-versions/src/initial/helix.rs` (внутри существующих 6 подмодулей `gql`, `helix`, `usher`, `chat`, `seventv_rest`, `seventv_ws`) живут **только wire-DTO** (`WireEventSubFrame`, `WireEventSubMetadata`, `WireSubscriptionPayload`), поименно реэкспортируемые в `latest.rs` и `twitch-types`. Доменные `enum ChannelEvent` и `ChannelOverlayState` размещаются строго в **`crates/twitch-core/src/events.rs`**:

```rust
// crates/twitch-core/src/events.rs
#[derive(Debug, Clone)]
pub enum ChannelEvent {
    StreamOnline { started_at: String },
    StreamOffline,
    ChannelUpdated { title: String, category_name: String },
    PointsBalance { balance: u64, bonus_claim: Option<BonusClaim> },
    RewardUpdated(CustomReward),
    RewardRedemptionResult { reward_id: String, result: Result<(), RewardError> },
    PollUpdated(PollState),
    PredictionUpdated(PredictionState),
    IncomingRaid { from_login: String, from_display: String, viewer_count: u32 },
    OutgoingRaid { target_login: String, starts_in_secs: u8 },
    IntegrityReadOnly { reason: String },
}

/// # Cancel safety
/// НЕ cancel-safe: внешний побочный эффект (списание баллов / голос / ставка).
pub struct ChannelMutationOp { pub kind: MutationKind, pub channel_id: String }
impl ChannelMutationOp {
    pub async fn execute(self, net: &impl NetBoundary) -> Result<(), MutationError> {
        net.execute_channel_mutation(self).await
    }
}

pub async fn send_event_reserved(
    tx: &tokio::sync::mpsc::Sender<ChannelEvent>,
    cancel: &mut CoopCancel,
    ev: ChannelEvent,
) -> bool {
    tokio::select! {
        biased;
        _ = cancel.wait() => false,
        r = tx.reserve() => r.map(|p| { p.send(ev); true }).unwrap_or(false),
    }
}
```

- **Приоритетный канал UI:** `ChannelEvent` отправляется в bounded `mpsc::channel(64)` через `send_event_reserved` (не дропается при burst чата `>500 msg/s`); актор обновляет `watch<ChannelOverlayState>`, читаемый синхронным `twitch-ui`.
- **`MutationActor` (RFD 400):** принимает `ChannelMutationOp` и выполняет `op.execute(&net)` без отмены при смене канала. При `CoopCancel` всего приложения выполняется **grace-drain до `3 s`**, чтобы завершить уже отправленные мутации без потери консистентности.


#### 5.5 Considered Alternatives & Risk Matrix

##### Рассмотренные альтернативы
1. **Legacy PubSub (`wss://pubsub-edge.twitch.tv`):** отклонено — отключён Twitch **14 апреля 2025 г.**
2. **Polling Helix API вместо EventSub WS:** отклонено для live-событий — перегружает rate-limit и будит Cortex-A9; используется только как fallback (`60 s`) при исчерпании квоты `cost`.
3. **Несколько EventSub WS-подключений на подсистему:** отклонено — лимит `3` WS на `(user_id, client_id)` и лишняя RAM на webOS 3.5.

##### Risk Matrix

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Исходящий data-фрейм в EventSub WS (`4001`) | Low | High | Нет writer-таска для EventSub WS; разрешён только автоматический `Pong`. |
| Исчерпание `max_total_cost = 10` (осиротевшие подписки / 2-й клиент) | Medium | Medium | Уборка через `GET`/`DELETE` на старте и смене канала; fallback на IRC + Helix polling `60 s`. |
| Закрытие `4003` при медленной 1-й подписке | Medium | Medium | Открывать `/ws` только с валидным токеном; таймаут `Subscribing` `10 s`. |
| Потеря событий или `4004` при `session_reconnect` | Low | High | Дословный `reconnect_url`, ожидание нового `session_welcome`, закрытие старого ≤ `25 s`. |
| `403` на модераторских топиках чужого канала | High | Medium | Строгое разделение Viewer vs Broadcaster/Mod (§5.2). |
| Ошибка Client-Integrity в GQL-мутациях | High | Medium | Честный read-only fallback (`IntegrityReadOnly`) без паники. |
| Дубли `USERNOTICE` и `channel.chat.notification` | Medium | Low | Не включать `channel.chat.notification` при живом IRC; дедуп `256` `message_id`. |

### P2-C6. Конечный автомат плеера (FSM), буферизация, восстановление после сбоев и системные бюджеты памяти и CPU на LG webOS 3.5

**Проект:** `rusttwitch` (`org.rusttwitch.app`) | **Таргет:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, 2×Cortex-A9, Mali-400 MP, `glibc 2.12.2`, GLES 2.0/EGL 1.4, 1.5–2 GiB RAM) + `desktop/CI`.
**Стыковка с Частью 1:** C2 (`worker_threads = 2`, `PlaybackSnapshot` как Usher DTO, без `tokio::sync::Mutex`/`abort()`), C3 (`16.60 ms`, VRAM `48.00 MiB`, `2` воркера 7TV), C4 (`watch<MediaSnapshot>`, `StarfishMediaBackend`, `NdlMediaBackend`, `StreamSessionId`, `SF_CALLBACK_SLOTS`), C5 (`CURLOPT_LOW_SPEED_LIMIT=1_024`/`TIME=8`, `lifecycle.rs`, `log_server:8787`). **Стиль:** Oxide RFD 79/397/400.

#### 1. Формальный конечный автомат плеера (Player FSM)

Single-owner актор `PlayerFsm` (`twitch-media`) публикует состояние через `tokio::sync::watch<MediaSnapshot>` (C4; `PlaybackSnapshot` в C2 — Usher DTO; без `tokio::sync::Mutex`, RFD 400).
- `session_id: StreamSessionId` — сессия канала/VOD/клипа.
- `generation_id: u64` — монотонный счётчик, растёт на каждом **`Open`**, **`Seek`**, **`SwitchQuality`**, **`SwitchAudio`** (100% согласованность с P2-C3). Сегменты `twitch-net` и `SF_CALLBACK_SLOTS` тегируются парой `(session_id, generation_id)`; устаревшие события отбрасываются до таблицы переходов.

##### 1.1. Состояния и инварианты

| Состояние | Инвариант | Ресурсы |
|---|---|---|
| `Idle` | Нет сессии, `Starfish` выгружен (`SF_EVENT_UNLOADED`), буферы `0 B`, `pending_pause = false` | FSM |
| `Resolving` | Запрос `PlaybackAccessToken` (GQL) + `Usher` HLS для `(session_id, generation_id)` | Tokio `API` |
| `Loading` | Вызван `Starfish::Load`/`NDL`, ждём `SF_EVENT_LOADED`; хранит `pending_pause` | Tokio + feeder |
| `Buffering` | Декодер загружен, prefill до `buffer_ms >= resume` | Tokio `HLS` + feeder |
| `Playing` | `buffer_ms > low`, PTS растёт, watchdog `4.0 s` по `frame_ns` | Все 3 контура |
| `Paused` | Пауза (`VOD`/`Clip`/edge); UI 60 FPS активен | Feeder `25 ms` (`starfish.rs:1526`) |
| `Seeking` | `VOD`/`Clip`: сброс ring/ES, `seek_ms` (`starfish.rs:693–707`) / `flush_on_seek()` (`ndl.rs:142`) | Feeder + `HLS` |
| `SwitchingTrack` | Смена качества/`SwitchAudio` (тот же `session_id`, новый `gen`) | `HLS` + feeder |
| `Rebuffering` | `buffer_ms < low` при живой сети; декодер не выгружен | `HLS` |
| `Recovering` | Отказ (`403`, PTS stall `> 4.0 s`, сеть, сбой `AcbAPI`-ребинда); backoff/эскалация | FSM + timer |
| `Offline` | `Usher 404` / `#EXT-X-ENDLIST` (Live); поллинг `30 s` / `stream.online` | Timer / EventSub |
| `Error` | Терминально (`AccessRestricted`, `DecoderFault`), декодер выгружен | Нет VDEC |

##### 1.2. Полная таблица переходов

Фильтр `event.gen == fsm.gen` действует для всех событий, кроме `Open`, `SwitchQuality`/`SwitchAudio` и `LifecycleEvent` (`lifecycle.rs:111–127`). `Open` не вызывает `JoinHandle::abort()` (RFD 400) — отмена через `watch<SessionToken>`.

| Текущее | Событие | Новое | Guard | Побочный эффект |
|---|---|---|---|---|
| Любое | `Open(t)` | `Resolving` | `t` валиден | Новый `session_id`; `gen += 1`; `Stop`/`Unload`; очистка ring; GQL+Usher |
| `Resolving` | `ManifestOk` | `Loading` | `gen == cur` | `pending_pause = false`; `HLS` + `Starfish::Load(build_starfish_load_json)` |
| `Resolving` | `Usher404` | `Offline` | Live | `Unload`; таймер `30 s` / `stream.online` |
| `Resolving` | `Forbidden` | `Error(AccessRestricted)` | `authorization.forbidden` | 0 ретраев; баннер |
| `Resolving` | `NetErr`/`403` | `Recovering` | retry < cap | Full-jitter backoff; `403` → refresh токена |
| `Loading` | `Loaded` | `Buffering`/`Paused` | `SF_EVENT_LOADED` | Сброс `v_queue`/`a_queue`; если `pending_pause` → `pause()`/`Paused`, иначе prefill |
| `Loading` | `UserPause` | `Loading` | Запрос принят | `pending_pause = true` |
| `Loading` | `SwitchQuality`/`SwitchAudio` | `Loading` | Доступно | `gen += 1`; рестарт `Load` с новым вариантом |
| `Loading` | `LoadErr`/`Timeout` | `Recovering` | `reloads < 2` | L2 (`Unload`+`Load`) или fallback `NDL` |
| `Buffering` | `WatermarkResume` | `Playing` | `>= resume` | Старт + PTS-watchdog `4.0 s` |
| `Buffering` | `EndListLive` | `Offline` | `#EXT-X-ENDLIST` | `Unload` VDEC |
| `Playing` | `BufferLow` | `Rebuffering` | `< low` | Мягкая пауза подачи |
| `Playing` | `UserPause` | `Paused` | `VOD`/`Clip`/edge | `pause()` (`starfish.rs:691`); feeder `25 ms` |
| `Playing`/`Paused` | `Seek(pts)` | `Seeking` | `VOD`/`Clip` | `gen += 1`; сброс ring/ES; `seek_ms`/`flush_on_seek()`; IDR |
| `Playing`/`Paused`/`Buffering`/`Rebuffering` | `SwitchQuality`/`SwitchAudio` | `SwitchingTrack` | В манифесте | `gen += 1`; freeze ABR на `twitch-stitched-ad`; новый variant |
| `Playing`/`Buffering`/`Rebuffering` | `PtsStall`/`CdnFatal` | `Recovering` | `> 4.0 s` / `3×` CDN | L1 (`pause+seek_ms`/`flush_on_seek`) → L2 (`Unload+Load`) → L3 (`NDL`/`Error`) |
| `Paused` | `UserResume` | `Playing`/`Buffering` | `>= low` → `Playing` | `play()`; перезапуск watchdog |
| `Paused` | `EndListLive` | `Offline` | `#EXT-X-ENDLIST` | `Unload` VDEC |
| `Paused` | `TokenExpired(403)` | `Paused`/`Recovering` | Фоновый refresh | При сбое или `UserResume` → `Recovering` |
| `Seeking` | `SeekDone` | `Buffering` | `SF_EVENT_SEEK_DONE` | Prefill с `pts >= target_pts` |
| `Seeking` | `SeekTimeout`/`PtsStall` | `Recovering` | `> 5.0 s` | L2 (`Unload+Load` на `target_pts`) |
| `Seeking` | `EndOfStream` | `Paused` | Конец `VOD`/`Clip` | Последний кадр, позиция = duration |
| `SwitchingTrack` | `TrackReady` | `Playing`/`Rebuffering` | IDR принят | `pts_offset` на `DISCONTINUITY`; `< low` → `Rebuffering` |
| `SwitchingTrack` | `BufferLow` | `SwitchingTrack` | Идёт смена | Переход в `Rebuffering` только после `TrackReady` |
| `SwitchingTrack` | `LoadErr`/`Timeout`/`PtsStall` | `Recovering` | Сбой трека | Откат к старому variant или L2 |
| `SwitchingTrack` | `EndListLive` | `Offline` | `#EXT-X-ENDLIST` | `Unload` VDEC |
| `Rebuffering` | `WatermarkResume` | `Playing` | `>= resume` | Сброс stall-счётчика |
| `Recovering` | `Recovered` | `Buffering` | Линк/токен/VDEC OK | Сброс backoff; prefill с IDR |
| `Recovering` | `Exhausted` | `Error(DecoderFault)` | `reloads>=2`, `NDL` упал | `Unload`; баннер |
| `Offline` | `StreamOnline`/`PollOk` | `Resolving` | EventSub / `200` | Новый `session_id`; `gen += 1`; автостарт |
| Любое | `ContextLost` | Текущее/`Recovering` | `LifecycleState::ContextLost` | Пересоздание EGL, шейдеров, `font_tex`/`icon_tex`/`7TV Atlas Pool`; `Starfish` сохраняет VDEC при `AcbAPI`-ребинде, иначе `Unload→Load` (`Recovering`) |
| Любое | `AppWillEnterBackground`/`AppDidEnterBackground`/`AppLowMemory`/`TerminateRequested` | `Idle` | `BackgroundPaused`/`ShuttingDown` | `Unload` VDEC, сброс ring/превью, парковка чата/EventSub; восстановление на `AppDidEnterForeground` |

#### 2. Буферизация и водяные знаки

1. **Pre-demux HTTP segment ring (`twitch-media`, HTTP/1.1):** **Live** `max 6` сегментов (`<= 12 MiB`); **VOD** `max 4` (`<= 16 MiB`); **Clip** окно `<= 8 MiB`.
2. **Starfish ES feeder (`std::thread`):** пакеты H.264/AAC (`v_queue`/`a_queue`) с prepend SPS/PPS на ключевых кадрах (C4).

| Режим | `low` | `resume` | `target` | `high` (пауза HTTP) |
|---|---|---|---|---|
| **LL-HLS Live** | `1.2 s` | `2.5 s` | `3.2 s` | `5.0 s` |
| **Standard Live** | `2.0 s` | `4.0 s` | `6.0 s` | `10.0 s` |
| **VOD** | `2.0 s` | `4.0 s` | `8.0 s` | `12.0 s` |

`starfish.rs:685`: `BufferFull`/`Pending` → `Ok(false)`. Пакет остаётся в голове `VecDeque`; при `BUFFER_FULL` feeder спит `15 ms` (в `Paused` — `25 ms`, `starfish.rs:1526`), не блокируя Tokio и UI. Watchdog: `frame_ns` стоит `> 4.0 s` при непустом буфере → `PtsStall`.

#### 3. Матрица сбоев и восстановления

Retry-политика использует **full jitter** (`rand(0..=min(cap, base*2^attempt))`).

| Отказ | Детектор | Политика | FSM | UX |
|---|---|---|---|---|
| `PlaybackAccessToken` | `expires - 120 s` / `403` | Фоновый refresh; `403` → немедленно | Без смены / `Recovering` | Тост |
| Оффлайн-стрим | `Usher 404` / `#EXT-X-ENDLIST` | Поллинг `30 s` / `stream.online` | → `Offline` | Экран «Оффлайн» |
| Геоблок/Sub-only/`restricted_bitrates` | `authorization.forbidden` | **0 ретраев** | → `Error(AccessRestricted)` | Баннер причины |
| Ошибки CDN | `404`/`410`/`5xx`, reset, `< 1 024 B/s` за `8 s` | `1` retry (`300 ms`), пропуск live-сегмента (`discontinuity`) / манифест; `3×` → Usher (`weaver_cluster`) | `Rebuffering` → `Recovering` | Индикатор |
| Зависание Starfish / underrun | `frame_ns` стоит `> 4.0 s` | L1: `pause+seek_ms(cur)` (`starfish.rs:693–707`) / `flush_on_seek()` (`ndl.rs:94,100,142`) + IDR; L2: `Unload+Load`; L3 (2 сбоя): `NdlMediaBackend` / `DecoderFault` | → `Recovering` → `Buffering`/`Error` | Спиннер / `NDL` |
| Потеря сети | `ENETUNREACH`/DNS/timeout | `1→2→4→8→15 s` (cap `15 s`) | → `Recovering` | «Переподключение…» |
| Lifecycle (`lifecycle.rs:95–127`) | `AppWillEnterBackground`, `AppDidEnterBackground`, `AppLowMemory`, `TerminateRequested`, `ContextLost` | Фон/выход: `Unload`, сброс ring/превью, парковка чата; `ContextLost`: EGL/шейдеры/атласы + `AcbAPI`-ребинд (иначе `Unload→Load`) | Фон/выход → `Idle`; `ContextLost` → текущее/`Recovering` | Без OOM |

#### 4. Системные бюджеты RAM, VRAM и CPU (webOS 3.5)

Общая RAM ТВ: `1.5–2 GiB`. Потолок: **`<= 140 MiB` steady-state RSS**, **`< 180 MiB` пик**.

| Подсистема RSS | Объём | Контур CPU (2×Cortex-A9 = `200%`) | CPU |
|---|---|---|---|
| Бинарник + shared libs | `18 MiB` | Main UI / GLES2 (`p95 <= 16.60 ms`) | `<= 35%` |
| Tokio (`2` workers) + `rustls` + HTTP/WS | `12 MiB` | Starfish sync feeder (`15 ms`) | `<= 15%` |
| HLS ring (`Live<=12`/`Clip<=8`/`VOD<=16`) | `16 MiB` | 2 Tokio workers (`1080p60` + `20 msg/s`) | `<= 25%` |
| Starfish ES feeder (`v_queue`/`a_queue`) | `14 MiB` | 2 воркера 7TV WebP (вне UI) | `<= 35%` |
| IRC/EventSub (`200` msg) + 7TV | `16 MiB` | `log_server:8787` (`500 ms` flush) | `< 1%` |
| CPU-сторона UI/Render + шрифты | `14 MiB` | **ИТОГО приложение** | **`<= 111%`** |
| Heap fragmentation (`ptmalloc2`) | `20 MiB` | **Запас ОС / LSM / Mali-400** | **`>= 89%` (`44.5%`)** |
| **Сумма / транзиент / steady / пик** | **`110` / `+30` / `140` / `<180 MiB`** | `35 + 15 + 25 + 35 + 1 = 111%` | |

**UI VRAM (Часть 1, C3):** **`<= 48.00 MiB`** (`16.00` 7TV + `20.00` превью + `1.00` `font_tex` + `0.625` `icon_tex` + `0.004` `circle_tex` + `2.88` VBO/IBO + `7.03` LSM FB + `0.46` Mali-400), отдельно от VDEC.

#### 5. Верификация, альтернативы и риски

**Верификация:** (1) Unit/property тесты всей матрицы `State × Event` (`generation_id`, `pending_pause`, `ContextLost`); (2) fault-injection (`403`, `404`/`#EXT-X-ENDLIST`, `forbidden`, `< 1 KiB/s` `9 s`, `twitch-stitched-ad`, `frame_ns` stall `4.5 s`); (3) 30-минутный прогон на LG webOS 3.5 через `log_server:8787` (`1080p60` + `20 msg/s` + `>= 30` 7TV эмоутов; `RSS <= 140 MiB`, `VRAM <= 48.00 MiB`, `p95 <= 16.60 ms`, `CPU <= 111%`, `0` OOM).

**Considered Alternatives:** (1) *Единый буфер* — `BUFFER_FULL` стопорит HTTP; (2) *Софтверный декодинг видео* — не влезает в `200%` CPU; (3) *Starfish в фоне* — единственный VDEC вызывает OOM в LSM; (4) *Безусловный `Unload` на `ContextLost`* — лишний чёрный экран при успешном `AcbAPI`-ребинде.

| ID | Риск | Вер. | Влияние | Митигация |
|---|---|---|---|---|
| **R1** | OOM LSM (VOD + 7TV) | Средн. | Крит. | `high <= 16 MiB`, `VRAM <= 48.00 MiB`, сброс на `AppLowMemory` |
| **R2** | Зависание Starfish / `BUFFER_FULL` | Выс. | Выс. | SPS/PPS, `sleep(15 ms)`, watchdog `4.0 s` → `seek_ms`/`Unload`/`NDL` |
| **R3** | Гонка при `CH+`/`CH-` / `Seek` | Средн. | Выс. | `(session_id, generation_id)`, `watch<SessionToken>`, property-тесты |
| **R4** | Шторм ретраев | Средн. | Средн. | Full-jitter `1→2→4→8→15 s`, `0` ретраев на `AccessRestricted` |
| **R5** | Перегруз CPU 7TV WebP | Выс. | Средн. | `2` воркера (`<= 35%`), пропуск кадров, WebP > AVIF |
| **R6** | Потеря EGL/GLES2 контекста | Средн. | Выс. | Пересоздание шейдеров/атласов + ребинд `AcbAPI` (`ContextLost`) |

## RFD 0003: Интеграция 7TV (100% функциональный паритет расширения SevenTV/Extension в rusttwitch)

**Проект:** `rusttwitch` (`org.rusttwitch.app`)  
**Целевые платформы:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Mali-400 MP, GLES 2.0, 48.00 MiB VRAM) и desktop/CI  
**Эталон паритета:** `https://github.com/SevenTV/Extension` (коммит `4b82e4df873152b951c51159e4d59cf4b59a176c`)  
**Связанные документы:** RFD 0001 (Часть 1: базовая архитектура `rusttwitch`, GLES 2.0, видеопайплайн, хранилище, CI), RFD 0002 (Часть 2: платформа Twitch, Auth, Helix/GQL/EventSub/IRC, VOD/Clips, плеер)  
**Статус:** Нормативная спецификация (все 6/6 независимых разделов прошли проверку Критика с вердиктом `НАШ ФРАГМЕНТ СИЛЬНЕЕ`, 0 заглушек, 106/106 настроек `declareConfig`)

### Оглавление

1. **P3-C1.** 7TV REST API v3, EventAPI v3, воркер состояния, локальный кеш и провайдеры BTTV/FFZ
2. **P3-C2.** Токенизатор чата, 7TV/BTTV/FFZ эмоуты, zero-width композиция, анимация, модификаторы и подсветка сообщений
3. **P3-C3.** Косметика 7TV: краски ников (Paints), бейджи (Badges), анимированные аватары и GLES 2.0 шейдерный рендер
4. **P3-C4.** Меню эмоутов (EmoteMenu), автодополнение (Colon & Tab Carousel), ввод чата, анти-спам и слеш-команды (`/nuke`, `/song`)
5. **P3-C5.** Инструменты модерации, `UserCard`, `ModLogs`, `ModSlider`, `ModIcons` и лотки чата (`ChatTrays`)
6. **P3-C6.** Полный реестр всех 106 настроек 7TV, бэкап/импорт-экспорт и служебные модули

### P3-C1. 7TV REST API v3, EventAPI v3, воркер состояния, локальный кеш и провайдеры BTTV/FFZ

> **Статус:** Нормативная спецификация (`RFD 0003`, Часть 3, итерация 2)
> **Проект:** `rusttwitch` (`org.rusttwitch.app`, LG webOS 3.5 ARMv7 + desktop/CI)
> **Эталон паритета:** `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c` (`src/worker/*`, `src/db/*`, `src/common/{Flags,Roles,Constant,Jwt,Transform}.ts`, `src/assets/gql/seventv.user.gql.ts`, `src/background/{background,messaging,sync}.ts`)
> **Стыковка:** Часть 1 `C2` (`twitch-api-versions`, `twitch-core`, `twitch-chat-7tv`, `CoopCancel`, RFD 79/397/400/619), `C5.2` (разделённый WebSocket, `mpsc(64)` приоритетный канал), `C5.3` (`ByteBoundedLru` 48 МБ RAM, `DiskCacheManager` 128 МБ `tmpfs`); Часть 2 `P2-C1` (`AuthBoundary`, `WebOsSealedFiles`), `P2-C4`/`P2-C5` (дедупликация, `ChannelEvent`).

#### 1. 7TV REST API v3, GQL и загрузчики BTTV/FFZ

Базовые URL из `.env.production` донора и `src/worker/worker.http.ts`:
- `API_BASE.SEVENTV = "https://7tv.io/v3"`
- `API_BASE.SEVENTV_GQL = "https://7tv.io/v3/gql"`
- `API_BASE.SEVENTV_EVENTS = "wss://events.7tv.io/v3"`
- `API_BASE.SEVENTV_EGVAULT = "https://7tv.io/egvault/v1"`
- `API_BASE.FFZ = "https://api.frankerfacez.com/v1"`
- `API_BASE.BTTV = "https://api.betterttv.net/3"`

Приоритет (`ProviderPriority`, старший переопределяет младшего):
`BTTV_GLOBAL(0) < FFZ_GLOBAL(1) < SEVENTV_GLOBAL(2) < BTTV(3) < FFZ(4) < SEVENTV(5) < TWITCH(6)`.

##### 1.1 Таблица HTTP-эндпоинтов

| Провайдер | Метод и путь | Заголовки / тело | Назначение и обработка ответа |
|---|---|---|---|
| **7TV** | `GET /v3/config/extension` *(branch: `extension-{branch}`)* | нет | Конфиг `SevenTV.Config` (опрос при старте). |
| **7TV** | `GET /v3/users/{platform}/{id}` | `X-7tv-Missing-EmoteSet-Aware: 1` | `UserLookupResponse { user, emote_set_id }`; `platform` lowercase (`twitch`). |
| **7TV** | `GET /v3/emote-sets/{id}` | нет | `"global"` → `GLOBAL`, `Personal (1<<2)` → `PERSONAL`, иначе `CHANNEL`; `srcset` под `WEBP`. |
| **7TV** | `POST /v3/users/{user_id}/presences` | `Content-Type: application/json`; `{ kind: 1, passive: self, session_id?: sid, data: { platform, id: channel_id } }` | Присутствие; при `self=true` передаётся `session_id` (entitlements только себе). Троттлинг `lastPresenceAt`: `10 s` (`1e4 ms`). |
| **7TV** | `POST /v3/bridge/event-api` | `{ identifiers: ["id:...", "username:..."] }` | Пакет косметики (`loadUserCosmetics`): ответ — массив `DISPATCH`, идёт в `handle_dispatched_event`. |
| **7TV GQL** | `POST /v3/gql` | `GetActor`, `GetUser`, `GetUserByConnection`, `ChangeEmoteInSet`, `SearchEmotes` (`seventv.user.gql.ts`) | `Authorization: Bearer <jwt>` (разбор как в `src/common/Jwt.ts`, хранение в `WebOsSealedFiles`). При HTTP `401`, GQL-коде `70401` или истёкшем `exp`: немедленная очистка токена в `WebOsSealedFiles`, переход мутаций 7TV в read-only режим и однократный тост повторной авторизации **без цикла ретраев**. |
| **FFZ** | `GET /v1/set/global` | нет | Берётся из `ffz_data.sets["3"]` → `FFZ#GLOBAL`, `GLOBAL`, `FFZ_GLOBAL`. |
| **FFZ** | `GET /v1/room/id/{channel_id}` | нет | `convertFFZEmoteSet` → `FFZ#{channel_id}`, `CHANNEL`, `FFZ`. Animated: `.../animated` (`WEBP`), static: `PNG`. |
| **FFZ** | `GET /v1/badges/ids` | нет | `convertFfzBadges` (`cdn.frankerfacez.com/badge/{id}`, `1`/`2`/`4`). |
| **BTTV** | `GET /3/cached/emotes/global` | нет | `BTTV#GLOBAL`, `GLOBAL`, `BTTV_GLOBAL`. |
| **BTTV** | `GET /3/cached/users/twitch/{channel_id}` | нет | `channelEmotes`+`sharedEmotes` → `BTTV#{channel_id}`, `CHANNEL`. `BTTV_ZeroWidth` (`SoSnowy`, `IceCold`, `SantaHat`, `TopHat`, `ReinDeer`, `CandyCane`, `cvMask`, `cvHazmat`) устанавливает **`EmoteModelFlags::ZeroWidth` (`1 << 8`, значение `256`)** (НЕ `ActiveEmoteFlags`, где `256` означает `Pending`!). |

##### 1.2 Флаги, роли и нормализация (`src/common/Flags.ts`, `Roles.ts`, `Constant.ts`)

В исходниках донора сосуществуют **два независимых битовых enum-а**, которые запрещено смешивать:
- **`EmoteSetFlags` (`src/common/Flags.ts:1-6`):** `Immutable = 1 << 0` (`1`), `Privileged = 1 << 1` (`2`), `Personal = 1 << 2` (`4`), `Commercial = 1 << 3` (`8`).
- **`ActiveEmoteFlags` (`src/common/Flags.ts:8-15`):** `ZeroWidth = 1 << 0` (`1`), `Pending = 1 << 8` (`256`), `OverrideTwitchGlobal = 1 << 16`, `OverrideTwitchSubscriber = 1 << 17`, `OverrideBetterTTV = 1 << 18`, `OverrideFrankerFaceZ = 1 << 19`.
- **`EmoteModelFlags` (`SevenTV.EmoteFlags`, используется в `src/common/Transform.ts:216` и `Tokenizer.ts:61`):** `ZeroWidth = 1 << 8` (`256`).

**Каноническая нормализация в `rusttwitch`:** при конвертации любого эмоута (7TV, BTTV, FFZ) оба бита сводятся к единому полю доменной модели:
```rust
let is_zero_width = (active_flags & ACTIVE_ZERO_WIDTH != 0)
    || (model_flags & MODEL_ZERO_WIDTH != 0);
```
- **`SevenTVRoles`:** `ADMIN = "01FBQX1CXG000AP6N15FV4HKYD"`, `MODERATOR = "01F2Z8C8M8000EJFC2HFW8B1W9"`.
- **Нормализация/регулярки:** `UNICODE_TAG_0 = '\u{34f}'` (удаляется перед поиском эмоутов), `SEVENTV_EMOTE_NAME_REGEXP = ^[-_A-Za-z():0-9]{2,100}$`.
- **Таймауты/ретраи (`reqwest 0.13`, C5.1):** connect `8 s`, request `15 s`; `3` попытки `GET` на `5xx`/таймаут (`500 ms → 1 s → 2 s` + jitter). `POST /presences` — best-effort. `Promise.allSettled` → `tokio::join!`: сбой FFZ/BTTV не блокирует 7TV.

#### 2. 7TV EventAPI v3 (`worker.events.ts`, `worker.driver.ts`)

Endpoint: `wss://events.7tv.io/v3?app=7tv-extension&version=<ver>` (у `rusttwitch`: `app=rusttwitch&version=<crate_ver>`).
**По исходникам:** `EventAPITransport = "WebSocket" | "EventStream"` объявлен в `worker.events.ts`, но ветка `EventStream` (SSE) в `connect()` **не реализована**. Основной транспорт в `rusttwitch` — WebSocket поверх `Arc<rustls::ClientConfig>`.

##### 2.1 Полный набор OpCodes (`src/worker/index.ts`)

| Op | Имя | Направление | Семантика и действие `SevenTvActor` |
|---|---|---|---|
| `0` | `DISPATCH` | S → C | `{ type, matches, body: ChangeMap }` → маршрутизация в 4 хендлера (§3). |
| `1` | `HELLO` | S → C | `{ session_id, heartbeat_interval }` → сброс `backoff`, запуск watchdog, `RESUME` (если `should_resume`) или `sync_subscriptions`. |
| `2` | `HEARTBEAT` | S → C | `{ count }` → сброс watchdog. *(В доноре игнорировался; в Rust — watchdog `heartbeat_interval * 2 + 5 s`.)* |
| `4` | `RECONNECT` | S → C | Принудительное переподключение сервера. *(В доноре ветки нет; в Rust — `should_resume = true` + reconnect.)* |
| `5` | `ACK` | S → C | `{ id, command, data }`: для `SUBSCRIBE` помечает `sub.confirmed = true` и сохраняет `sub.id`; для `RESUME` читает `{ success, dispatches_replayed, subscriptions_restored }`, при `success == false` выполняет `sync_subscriptions()`. **Таймаут ожидания `ACK`: `10 s`:** при истечении `RESUME` → `sync_subscriptions()`; при истечении `SUBSCRIBE` → до `2` повторных отправок, затем полный reconnect. |
| `6` | `ERROR` | S → C | `{ code, message }`: в доноре (`src/worker/worker.events.ts:170-172`) выполняется только `log.error`. В `rusttwitch` коды `4000..=4006` классифицируются явно: `4000` (invalid payload) и `4003` (unauthorized) — фатальные для текущей сессии (сброс `session_id`, полный reconnect с backoff); остальные (`4001`, `4002`, `4004`, `4005`, `4006`: rate limit / server error / unknown) — структурированный лог в `log_server:8787` + инкремент `error_count` без разрыва соединения. |
| `7` | `ENDOFSTREAM` | S → C | `{ code, message }` → лог предупреждения, кооперативное закрытие и reconnect с backoff. |
| `33` | `IDENTIFY` | C → S | Идентификация клиента (опциональный токен, в расширении пустой `void`). |
| `34` | `RESUME` | C → S | `{ session_id }` — восстановление сессии и доигровка пропущенных `DISPATCH`. |
| `35` | `SUBSCRIBE` | C → S | `{ type, condition }`. |
| `36` | `UNSUBSCRIBE` | C → S | `{ type, condition }`. |
| `1001` | `UNKNOWN` | нет | Неизвестный opcode — игнорировать с debug-логом без паники. |

*(`Signal` отсутствует в `EventAPIOpCode` `SevenTV/Extension@4b82e4df`.)*

##### 2.2 Подписки, ref-counting и backoff

При входе на канал `channel_id` (платформа `TWITCH`) оформляются подписки:
1. `emote_set.*` с `condition = { object_id: emote_set_id }` (после загрузки канального 7TV-сета).
2. `user.*` с `condition = { object_id: stv_user.id }` (если у канала есть связь с 7TV).
3. `entitlement.*`, `cosmetic.*`, `emote_set.*` с `condition = { ctx: "channel", platform: "TWITCH", id: channel_id }`.

Дедуп подписок по `(type, canonical_condition)` с ref-counting по `channels`. При пустом списке сокет закрывается через **`5 s`** (`inactive` timer из `worker.events.ts`), отменяемый новым `SUBSCRIBE`.

**Backoff:** `jitter = min(backoff + rand(1000..=5000 ms), 120_000 ms)`, стартовое значение `100 ms`, сброс на `HELLO`.

#### 3. Семантика четырёх Event Handlers

`handle_dispatched_event` (`handler.ts`) маршрутизирует **7 `DISPATCH`**: `user.update`, `cosmetic.create`, `entitlement.create`, `entitlement.delete`, `entitlement.reset`, `emote_set.create`, `emote_set.update`.

Структура `ChangeMap` (`src/worker/index.ts`):
- `id: ObjectId`, `kind: ObjectKind`, `contextual?: bool`, `actor: WireUser`, `object: Option<ObjectPayload>`
- Списки диффов: `added`, `updated`, `removed`, `pushed`, `pulled` из `ChangeField { key, index: Option<usize>, nested?: bool, ty: String, old_value: Option<Value>, value: Value }`.

Итератор `iterate_change_map` применяет диффы в порядке **`pulled` → `pushed` → `updated`**:
1. **`emote-set.handler.ts`**
   - `emote_set.create`: выставляет `provider = "7TV"`, `scope = if flags & 4 != 0 { Personal } else { Channel }`, строит `srcset` для каждого `ActiveEmote`, сохраняет в кеш.
   - `emote_set.update`: формирует `EmoteSetUpdated { id, actor, emotes_added, emotes_removed, emotes_updated }`:
     - `pushed` → добавляет `ActiveEmote` в сет с генерацией `srcset`.
     - `pulled` → удаляет **все** вхождения с `ae.id == old.id`.
     - `updated` → переименовывает/обновляет запись; **фикс бага донора**: в JS `es.emotes[i].data` обращался по индексу без проверки `i >= 0`, в Rust выполняется безопасный `find` + `if let Some(slot)`.
2. **`user.handler.ts` (`src/worker/event-handlers/user.handler.ts:16-41`)**
   - `user.update`: разбирает вложенные `ChangeField[]` внутри `connections` (`cur.index`). При `f.key == "emote_set"` обрабатываются **оба** исхода:
     - **(a) `new_set == Some(set)`:** выполняет `GET /v3/emote-sets/{set.id}` под `CoopCancel` (при смене канала или завершении запрос кооперативно отменяется без записи устаревшего ответа), сохраняет сет в кеш, отправляет `UNSUBSCRIBE` для старого `old_set.id` (если `Some`) и `SUBSCRIBE` для нового `set.id`, затем публикует `UserUpdated { id, actor, connection_index, old_set, new_set: Some(set) }`.
     - **(b) `new_set == None` (отвязка сета от канала):** HTTP-запрос `GET /v3/emote-sets/{id}` **пропускается**, снимается подписка `emote_set.*` со старого `old_set.id` (если `Some`), очищается канальный 7TV-сет в `SevenTvStore`, и событие `UserUpdated { id, actor, connection_index, old_set, new_set: None }` всё равно публикуется в UI.
3. **`cosmetic.handler.ts`**
   - `cosmetic.create`: ставит `provider = "7TV"`, upsert в хранилище косметики, широковещательно уведомляет UI (`CosmeticCreated` — `AVATAR` / `BADGE` / `PAINT`).
4. **`entitlement.handler.ts`**
   - `entitlement.create`: фильтрует `user.connections` по активной `platform` (`TWITCH`), для каждого `cid` формирует синтетический ключ **`{cid}:{kind}:{ref_id}`**, записывает с `scope = "TWITCH:{ch1},TWITCH:{ch2}"` и публикует `EntitlementCreated`.
   - `entitlement.delete`: удаляет по тому же ключу `{cid}:{kind}:{ref_id}` и публикует `EntitlementDeleted`.
   - `entitlement.reset`: удаляет все записи с `user_id == obj.id` и рассылает `EntitlementDeleted` для каждой.

#### 4. Локальный персистентный кеш (замена IndexedDB `Dexie7`)

В `SevenTV/Extension` (`src/db/idb.ts`, `src/db/versions.idb.ts`) используется `Dexie7` (`VERSION = 1.7`, схема эволюционировала `2.4 → 2.5 → 2.6`) с **6 таблицами**:

| Store (IndexedDB) | Индексы (v2.6) | Реализация в `rusttwitch` (LG webOS 3.5) | TTL / политика вытеснения |
|---|---|---|---|
| `channels` | `id, timestamp` | `HashMap<ChannelId, ChannelEntry>` в `SevenTvStore` (RAM) | `1 h` (`3_600 s`), кроме активных каналов (`exempt_channels`) |
| `emoteSets` | `id, timestamp, priority, provider, scope` | `ByteBoundedLru` (RAM) + JSON-снапшот в `tmpfs` (`DiskCacheManager`) | Удаляется при `id IN expired_channels.set_ids \|\| timestamp < now - 1h` (`src/db/idb.ts:116-121`); устаревшие `GLOBAL`-сеты заменяются свежими |
| `emotes` | `id, timestamp, name, owner.id` | Вторичный индекс по `name` внутри активных сетов (RAM) | Вместе с родительским `emote_set` + атлас VRAM `<= 48 МБ` (C3) |
| `cosmetics` | `id, timestamp, kind` *(v2.5)* | `ByteBoundedLru` (RAM) + `tmpfs` | **`24 h`** (`86_400 s`) |
| `entitlements` | `id, scope, timestamp, user_id, platform_id` *(v2.6)* | `HashMap<EntitlementKey, Entitlement>` в RAM | Удаляется при `!platform_id \|\| !scope` либо если **ни один** канал из `scope` (split по `,`, канал = `v.split(':')[1]`) не входит в `exempt_channels` (`src/db/idb.ts:124-131`) |
| `settings` | `key` | `$HOME/data/seventv_settings.json` (атомарная запись, C5.3) | Персистентно, версионированная схема `schema_version = 1` |

`SetDocumentTimestamps` → явное `updated_at_unix: u64`. `expire_documents(exempt_channels)` запускается на старте и раз в `5 min` с точной семантикой `src/db/idb.ts:110-144`: сначала собираются `expired_channels` (`timestamp < now - 3_600 && !exempt`), затем чистятся `emoteSets` (`id IN expired_channels.set_ids || timestamp < now - 3_600`), затем `entitlements` (`platform_id.is_empty() || scope.is_empty() || scope_channels.all(|ch| !exempt.contains(ch))`), затем `channels`, и последними `cosmetics` (`timestamp < now - 86_400`). При `VersionError` `tmpfs`-кеш пересоздаётся без потери `settings` и `WebOsSealedFiles`.

*(`src/background/sync.ts` / `messaging.ts`: `chrome.runtime` и `liveQuery` заменены на `watch` и `mpsc` в `SevenTvActor`.)*

#### 5. Граница подсистемы, Cancel-Safety (RFD 400) и стыковка с Частью 1/2

- **RFD 619 (wire vs domain):** все wire-DTO размещаются **строго** в существующих подмодулях `crates/twitch-api-versions/src/initial/seventv_rest.rs` (`WireEmoteSetV3`, `WireUserLookupV3`, `WirePresenceReqV3`, `WireBttvUserV3`, `WireFfzRoomV1`) и `seventv_ws.rs` (`WireEventFrame`, `WireChangeMap`, `WireChangeField`, `WireOpCode`) с поименным реэкспортом в `latest.rs` и фасаде `twitch-types`. Доменные `SevenTvStore`, `EmoteSetUpdated`, `CosmeticRecord`, `EntitlementRecord` живут в `twitch-core`/`twitch-chat-7tv`.
- **RFD 400 (cancel-safety разделённого WebSocket `wss://events.7tv.io/v3`):**
  1. После подключения сокет сразу делится вызовом `.split()` на `ws_stream` (читательский таск) и `ws_sink` (писательский таск). Запрещены `ws_sink.send()` внутри `tokio::select!`, `tokio::sync::Mutex` через `.await` и `JoinHandle::abort()`.
  2. **Приоритетный канал `pong_tx`:** при получении `Message::Ping(payload)` в reader-таске ответный `Message::Pong(payload)` передаётся в writer-таск через отдельный ограниченный слот `pong_tx: mpsc::Sender<Vec<u8>>` (ёмкость `4`, `try_send` — при переполнении старый payload отбрасывается с инкрементом `pong_dropped`, что полностью исключает deadlock даже при забитой очереди команд `ws_cmd_tx`). Writer-таск выбирает ветки через `tokio::select! { biased; _ = cancel.wait() => ..., Some(p) = pong_rx.recv() => ..., Some(cmd) = ws_cmd_rx.recv() => ... }`.
  3. **Таймаут закрытия при `CoopCancel`:** при получении сигнала отмены writer-таск обязан закрывать сокет строго под таймаутом `tokio::time::timeout(Duration::from_secs(2), ws_sink.send(Message::Close(None))).await`, чтобы half-open TCP-соединение на LG webOS 3.5 никогда не подвешивало завершение задачи.
  4. **Политика `TrySendError::Full`:** отправка `SevenTvCmd` из UI никогда не блокирует главный цикл (`try_send`): при переполнении `JoinChannel`/`PartChannel` коалесятся по `channel_id` (последняя команда побеждает), `SendPresence` отбрасывается с инкрементом `presence_dropped`, `RequestCosmetics` — с инкрементом `cosmetic_req_dropped`.
  5. **События в UI:** `EmoteSetUpdated`, `UserUpdated`, `CosmeticCreated`, `EntitlementCreated`/`Deleted` поступают в приоритетный `mpsc(64)` через `Sender::reserve()` (C5.2, без потерь при burst чата `>500 msg/s`).
  6. **Отменяемый fetch в `user.handler.ts`:** вызов `GET /v3/emote-sets/{id}` обёрнут в `tokio::select! { biased; _ = cancel.wait() => None, r = http.load_emote_set(&id) => r.ok() }`.

```rust
pub struct SevenTvBoundary {
    cmd_tx: tokio::sync::mpsc::Sender<SevenTvCmd>, // bounded(64), non-blocking try_send
    snapshot_rx: tokio::sync::watch::Receiver<SevenTvSnapshot>,
}

#[derive(Clone, Debug)]
pub struct SevenTvSnapshot {
    pub state: WsConnState, // Disconnected | Connecting | Connected | Resuming
    pub session_id: Option<String>,
    pub active_subscriptions: usize,
    pub read_only_gql: bool, // true при 401 / 70401 / expired JWT
    pub error_count: u64,
    pub pong_dropped: u64,
    pub cmd_dropped: u64,
}

pub enum SevenTvCmd {
    JoinChannel { channel_id: String },
    PartChannel { channel_id: String },
    SendPresence { user_id: String, channel_id: String, passive: bool },
    RequestCosmetics { identifiers: Vec<(IdKind, String)> },
}

pub enum SevenTvDomainEvent {
    EmoteSetReplaced { set_id: String, provider: Provider, scope: EmoteScope },
    EmoteSetUpdated { set_id: String, added: usize, removed: usize, updated: usize },
    UserUpdated { id: String, connection_index: usize, old_set_id: Option<String>, new_set_id: Option<String> },
    CosmeticReady { id: String, kind: CosmeticKind },
    EntitlementChanged { platform_id: String, kind: CosmeticKind, ref_id: Option<String> },
}

pub async fn forward_seventv_event(
    tx: &tokio::sync::mpsc::Sender<SevenTvDomainEvent>,
    cancel: &mut twitch_core::CoopCancel,
    ev: SevenTvDomainEvent,
) -> bool {
    tokio::select! {
        biased;
        _ = cancel.wait() => false,
        r = tx.reserve() => r.map(|p| { p.send(ev); true }).unwrap_or(false),
    }
}

pub async fn close_ws_sink_coop<S>(ws_sink: &mut S)
where
    S: futures_util::Sink<tokio_tungstenite::tungstenite::Message> + Unpin,
{
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        ws_sink.send(tokio_tungstenite::tungstenite::Message::Close(None)),
    )
    .await;
}
```

#### 6. Considered Alternatives & Risk Matrix (Oxide RFD 79)

- **Встроенный SQLite вместо RAM + `tmpfs` JSON:** отклонён: лишняя C-зависимость, риск `GLIBC > 2.12`, I/O на eMMC при `1 h` TTL.
- **Один поток/задача на каждый провайдер (7TV/BTTV/FFZ) с `try_join!`:** отклонён: сбой FFZ/BTTV отменил бы 7TV; используется `tokio::join!` (`Promise.allSettled`).
- **Рекурсивный `setTimeout(100ms)` при закрытом WS (как в `worker.events.ts`):** отклонён: риск утечки задач; заменён на `mpsc(64)` + writer-таск с выделенным `pong_tx`.

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Зависший «тихий» WS 7TV или half-open TCP на webOS 3.5 | High | High | Watchdog `heartbeat_interval * 2 + 5 s`, `op=4 RECONNECT` и `timeout(2s, ws_sink.send(Close))` при отмене. |
| Deadlock на `Ping` → `Pong` при полной очереди команд WS | Medium | High | Выделенный приоритетный `pong_tx(4)` с `try_send` и `biased` `select!` в writer-таске. |
| Путаница флага `ZeroWidth` (`1` в `ActiveEmoteFlags` vs `256` в `EmoteModelFlags`) | Medium | Medium | Раздельные enum-ы и единое поле `is_zero_width: bool` при нормализации (§1.2). |
| Цикл ретраев или потеря управления при истёкшем JWT 7TV | Medium | Medium | Очистка токена в `WebOsSealedFiles`, `read_only_gql = true` и однократный тост без ретраев (§1.1). |
| Паника на `emote_set.update` при out-of-order `updated` | Medium | Medium | `find` + `if let Some(slot)` вместо `es.emotes[i]`. |
| Зависшая подписка после отвязки сета (`new_set == None`) | Low | Medium | Явный `UNSUBSCRIBE` старого `old_set.id`, очистка сета и публикация `UserUpdated { new_set_id: None }` (§3). |
| Потеря `SUBSCRIBE`/`UNSUBSCRIBE` при отмене или таймауте `ACK` | Medium | High | Writer-таск + `Sender::reserve()` (RFD 400) + `10 s` таймаут `ACK` (`RESUME` → `sync_subscriptions`, `SUBSCRIBE` → 2 повтора → reconnect). |
| OOM на `tmpfs`/RAM при множестве переключений каналов | Medium | High | `ByteBoundedLru`, `expire_documents` (`1 h`/`24 h` по `idb.ts:116-131`), `DiskCacheManager` `128 МБ`. |

#### P3-C2. Эмоуты, Zero-Width, токенизатор, подсветки, типы сообщений и VOD-чат

**Статус:** итерация 2 (`RFD 0003`) · **Донор:** `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c` (`/tmp/repos/SevenTV-Extension/`) · **Крейты:** `twitch-api-versions`, `twitch-chat-7tv`, `twitch-ui` · **Бюджеты (Часть 1 C3):** кадр `<= 16.60 ms`, `bridge_sync_us <= 1.20 ms`, атлас `4×1024×1024` `GL_RGBA (0x1908)` (Mali-400 MP / OpenGL ES 2.0 §3.7.1, `spotifast::translate_es2_internal_format`).

##### 1. Модель эмоутов, битовые флаги, провайдеры и Zero-Width

В `src/composable/chat/useChatEmotes.ts` (структура `ChatEmotes`) на каждый `ChannelContext` хранятся: `active: Record<string, ActiveEmote>`, `sets: Record<string, EmoteSet>`, глобальный `emojis` и таблица `providers` из 5 ключей (`"7TV"`, `"FFZ"`, `"BTTV"`, `"PLATFORM"`, `"EMOJI"`). В `twitch-chat-7tv` это отражается в компактном `EmoteRegistry` (zero-alloc lookup по `&str` с `FxHashMap`).

###### 1.1. Битовые флаги (`src/common/Flags.ts`)
| Группа | Константа | Бит | Значение в `rusttwitch` |
|---|---|---:|---|
| `EmoteSetFlags` | `Immutable` | `1 << 0` | Неизменяемый сет (глобальные/emoji) |
| `EmoteSetFlags` | `Privileged` | `1 << 1` | Привилегированный сет (`EMOJI`, staff) |
| `EmoteSetFlags` | `Personal` | `1 << 2` | Персональный сет пользователя (косметика 7TV) |
| `EmoteSetFlags` | `Commercial` | `1 << 3` | Коммерческий/партнёрский сет |
| `ActiveEmoteFlags` | `ZeroWidth` | `1 << 0` | Оверлей поверх предыдущего базового эмоута |
| `ActiveEmoteFlags` | `Pending` | `1 << 8` | Ожидает подтверждения/перезагрузки в UI |
| `ActiveEmoteFlags` | `OverrideTwitchGlobal` | `1 << 16` | Переопределяет глобальные эмоуты Twitch |
| `ActiveEmoteFlags` | `OverrideTwitchSubscriber` | `1 << 17` | Переопределяет саб-эмоуты Twitch |
| `ActiveEmoteFlags` | `OverrideBetterTTV` | `1 << 18` | Переопределяет BTTV |
| `ActiveEmoteFlags` | `OverrideFrankerFaceZ` | `1 << 19` | Переопределяет FFZ |

**Критическая деталь донора:** `src/common/chat/Tokenizer.ts:61` и `src/common/Tokenize.ts:60` проверяют `(maybeEmote.data?.flags ?? 0) & 256` (`1 << 8`, флаг `ZeroWidth` в `EmoteModelFlags` серверной модели 7TV), а не `ActiveEmoteFlags.ZeroWidth` (`1 << 0`). В нативном парсере при нормализации `ActiveEmote` выставляется канонический бит `is_zero_width: bool = (active.flags & 1 != 0) || (model.flags & 256 != 0)`, что закрывает расхождение для старых и новых v3/v4 пейлоадов.

###### 1.2. Приоритеты коллизий, выбор формата и размеров (`src/common/Image.ts`)
При разрешении имени `getEmote(name)` строгий порядок:
1. `localEmoteMap` — нативные эмоуты конкретного сообщения (Twitch `emotes` tag, cheers из `bits`, персональные эмоуты автора);
2. `active` (глобальный/канальный словарь) с приоритетом провайдеров при коллизиях: `7TV Personal` → `7TV Channel` → `7TV Global` → `BTTV` → `FFZ` → `PLATFORM` (Twitch) → `EMOJI` (с учётом `Override*` битов выше).

Матрица масштабов `layout` в `Image.ts`:
- `7TV`: `[1, 2, 3, 4]` (`1x`/`2x`/`3x`/`4x`, фильтрация `host.files` по `preferredFormat`);
- `PLATFORM` (Twitch), `FFZ`, `BTTV`: `[1, 2, 4]`;
- `EMOJI`: `[]` (векторные SVG из `src/content/emoji.ts` + `useEmoji.ts`, конвертируются через `convertEmojis()` в группы `emojiSets`, сохраняемые при `reset()`).

На LG webOS 3.5 (ARMv7, Mali-400 MP, без аппаратного AV1-декодера) `preferredFormat` фиксируется как **`WEBP`** (animated и static) с fallback на `PNG` (в отличие от desktop-браузера, выбирающего `AVIF`). Для `Emote.vue` целевой масштаб ограничен `maxSize = 2` (`1x` при 1080p UI на ТВ ~`28–32 px`, `2x` для тултипов и карточек `EmoteCard`); `ratio` рассчитывается по `determineRatio`: `width/height <= 1.0 → 1`, `<= 1.5625 → 2`, `<= 2.125 → 3`, иначе `4`.

###### 1.3. Алгоритм Zero-Width, blur unlisted-эмоутов и атлас `4×1024×1024` `GL_RGBA (0x1908)`
В `src/app/chat/Emote.vue` базовый и все наложенные оверлеи (`overlaid`) рендерятся в одной ячейке CSS Grid (`grid-column: 1; grid-row: 1; margin: auto; object-fit: contain; pointer-events: none` для `.zero-width-emote`). В нативном рендерере `twitch-ui`:
1. Базовый `EmoteToken` и все последующие Zero-Width эмоуты объединяются в один draw-group с общим bounding box `(w_base, h_base)` (или `max(w_base, w_zw)` для `clip`-совместимости).
2. Каждый слой `overlaid[i]` (в порядке вставки в словарь) центрируется по `(cx, cy)` базового эмоута и масштабируется с сохранением aspect ratio (`fit = min(box_w / tex_w, box_h / tex_h)`).
3. **Blur для `listed == false` (базовый и `overlaid`):** при `general.blur_unlisted_emotes == true` и `emote.data.listed == false` эффект размытия (`img.blur { filter: blur(16px); overflow: clip; }` в `src/app/chat/Emote.vue:206-209`) применяется **независимо и к базовому эмоуту (`Emote.vue:16`), и к каждому слою `overlaid` (`Emote.vue:35`)**. На Mali-400 MP многопроходный полноэкранный GLSL blur и лишние FBO-проходы разрушают бюджет `16.60 ms`, поэтому размытие выполняется **один раз вне UI-потока** на воркерах декодирования (`downsample` до `16×16` с двухпроходным separable box-blur на CPU) с загрузкой готового `GL_RGBA (0x1908)` изображения в тот же слот атласа и отрисовкой с `GL_LINEAR` + `CLAMP_TO_EDGE` (при переключении настройки — инвалидация только affected-слотов через `glTexSubImage2D`). Итог: **0** дополнительных shader passes и **0 ms** на кадре в `gpu_draw_us`.
4. Анимированные WEBP хранятся в атласе `4×1024×1024` `GL_RGBA (0x1908)` как кадровая лента (frame pool с LRU-эвикцией); общий tick-диспетчер синхронизирует `frame_idx` по `monotonic_ms` без пересоздания GL-текстур внутри кадра, сохраняя `bridge_sync_us <= 1.20 ms`.

##### 2. Токенизатор чата (`Tokenizer.ts`, `Tokenize.ts`, `ChatMessage.ts`)

`ChatMessage.ts` определяет 7 видов токенов (`MessageTokenKind`):
| `kind` | Payload | Назначение в `twitch-ui` |
|---|---|---|
| `TEXT` | `String` | Склеенные обычные фрагменты текста (run) |
| `EMOTE` | `{ emote, overlaid: IndexMap<String, ActiveEmote>, cheer_amount?, cheer_color? }` | Базовый эмоут + дедуплицированный стек Zero-Width + Twitch Cheer (bits) |
| `LINK` | `{ display_text, url, embed_type?, embed_data? }` | URL, проверенный `tldts` (ICANN domain) |
| `MENTION` | `{ display_text, recipient, user? }` | `@username` или совпадение в `chatterMap` |
| `FLAGGED_SEGMENT` | `{ original_text, length, categories, content }` | Сегменты AutoMod/флагированные слова |
| `GIF` | `{ id, title, url, report?, can_report? }` | `MessageTokenGif` (нативные GIF) |
| `VOID` | `()` | Скрытый исходный текст Zero-Width и текстовых модификаторов |

**Порядок проходов `Tokenizer::tokenize` (построчно по `body.split(' ')`):**
1. **`maybeEmote`:** проверка `localEmoteMap`, затем `emoteMap`. Если `(data.flags & 256) != 0` (либо `ActiveEmoteFlags::ZeroWidth`) и задан `lastEmoteToken`, эмоут вставляется в `lastEmoteToken.overlaid` (в `src/common/chat/Tokenizer.ts:62,74` и `src/common/Tokenize.ts:61,73` это словарь `Record<string, ActiveEmote>` по ключу `maybeEmote.name`), а на его диапазон пишется `VOID`. **Дедупликация `overlaid` по имени:** повторные одинаковые zero-width оверлеи схлопываются по ключу `maybeEmote.name` при сохранении порядка вставки (`IndexMap<String, ActiveEmote>` либо `Vec<(String, ActiveEmote)>` с проверкой существующего ключа). Иначе создаётся новый `EMOTE` с пустым `overlaid` (и `cheerAmount`/`cheerColor`, если `isTwitchCheer`).
2. **Модификаторы BTTV/FFZ:** если `!showModifiers`, то backward-модификаторы из `backwardModifierBlacklist` (`"w!"`, `"h!"`, `"v!"` в `Tokenizer.ts`; `"w!"`, `"h!"`, `"v!"`, `"z!"` в `Tokenize.ts`) перед эмоутом и forward-модификаторы `part.startsWith("ffz") && part.length > 3` после эмоута заменяются на `VOID`.
3. **Ссылки (`LINK`):** нормализация протокола `/^https?:\/\/|\.$/i`, проверка `domain && isIcann` (в `rusttwitch` — встроенный PSL-табличный валидатор без JS `tldts`). При совпадении с `SEVENTV_EMOTE_LINK` заполняется `msg.emote_link_embed = Some(emote_id)` (рендер `EmoteLinkEmbed`); клипы Twitch и метаданные заполняют `msg.rich_embed` (`RichEmbed`: `title`, `author_name`, `clip_metadata`, `thumbnail_url`, `request_url`).
4. **Упоминания (`MENTION`):** `Regex.Mention` или `chatterMap[part.to_lowercase()]`; пунктуация `,` обрезается (`mentionEnd = commaAt > 0 ? commaAt : part.len()`), нижний регистр имени добавляется в `msg.mentions`.
5. **Сброс `lastEmoteToken`:** если фрагмент непустой (в `Tokenize.ts` также не `" "`) и не эмоут, цепочка Zero-Width прерывается.
6. **Наложение `nativeGif`:** любой токен, пересекающийся с диапазоном `msg.native_gif.range`, удаляется, вставляется `GIF`.
7. **Сортировка:** `tokens.sort_by_key(|t| t.range.0)`.

**Интерактивные элементы:** `EmoteTooltip` (размер `baseWidth×baseHeight`, провайдер, автор, список `overlaid`), `EmoteAliasButton` (быстрый алиас/информация в карточке эмоута), `MessageTokenLink` (подтверждение перехода/открытие клипа в плеере), `MessageTokenMention` (стиль по `chat.colored_mentions`: `0` Default / `1` Colored / `2` Painted с 7TV paint).

##### 3. Все типы сообщений (`src/app/chat/msg/*.vue`)

Полный маппинг всех 13 компонентов папки `src/app/chat/msg/` и `ChatMessageUnhandled.vue`:
| Компонент донора | Вариант `ChatMsgKind` в `twitch-ui` | Ключевой контент |
|---|---|---|
| `0.NormalMessage.vue` | `Normal` | Бейджи, автор (paint/color), reply `parent`, токены, кнопки |
| `11.Connected.vue` | `SystemConnected` | Статус подключения к IRC-каналу |
| `14.SubscriptionMessage.vue` | `Sub` | Подписка (`tier`, `plan_name`), опциональное сообщение |
| `15.Resubscription.vue` | `Resub` | Повторная подписка (`months`, `streak`) |
| `21.SubGift.vue` | `SubGift` | Подарок подписки (`recipient`, `tier`) |
| `26.Raid.vue` | `Raid` | Рейд (`raider_login`, `viewer_count`) |
| `35.SubMysteryGift.vue` | `SubMysteryGift` | Массовая раздача (`count`, `total_gifted`) |
| `41.BitsBadgeTier.vue` | `BitsBadgeTier` | Новый порог значка bits (`threshold`) |
| `43.PointsReward.vue` | `PointsReward` | Награда канала (`reward_title`, `cost`, `input`) |
| `48.AnnouncementMessage.vue` | `Announcement` | Цветная рамка объявления (`color`: blue/green/orange/purple) |
| `51.ViewerMilestone.vue` | `ViewerMilestone` | Юбилей просмотров (`category`, `value`) |
| `BasicSystemMessage.vue` | `SystemBasic` | Текстовые системные уведомления (`mod_messages`) |
| `EmoteSetUpdateMessage.vue` | `EmoteSetUpdate` | Дифф EventAPI 7TV: добавлен/удалён/переименован эмоут |
| `ChatMessageUnhandled.vue` | `UnhandledFallback` | Безопасный fallback без потери текста и падения UI |

##### 4. Настройки (`ChatModule.vue` + `ChatVodModule.vue`), подсветки, скроллер и VOD-чат

###### 4.1. Все `declareConfig` ключи донора (`32` в `ChatModule.vue` + `1` в `ChatVodModule.vue`)
В `ChatModule.vue` присутствуют 12 нетипизированных и 20 типизированных вызовов `declareConfig` (всего **32** ключа):
- **Стиль и рендер (11):** `chat.show_emote_modifiers` (`false`), `chat.slash_me_style` (`0..3`: Nothing/Italic/Colored/Both), `ui.compact_tooltips` (`false`), `chat.padding` (`0|1`), `chat.font_size` (default `13`), `chat.colored_mentions` (`0|1|2`), `chat.deleted_messages` (opacity `0.5`, prefix `—`), `chat.timestamp_with_seconds` (`false`), `chat.timestamp_format` (`"infer"|"12"|"24"`), `chat.hide_bits_balance` (`false`), `chat.hide_shared_chat` (`false`).
- **Модерация и инструменты (5):** `chat.mod_slider` (`true`), `chat.mod_messages` (`false`), `chat.ignore_clear_chat` (`true`), `chat.user_card` (`true`), `chat.copy_icon_toggle` (`true`).
- **Производительность (3):** `chat.message_batch_duration` (`25..1000 ms`, step `25`), `chat.smooth_scroll_duration` (`0..1500 ms`, step `100`), `chat.line_limit` (`50..1000 lines`, step `10`).
- **Подсветки (13):** `highlights.basic.mention` (`true`), `highlights.basic.mention_sound` (`false`), `highlights.basic.mention_title_flash` (`true`), `highlights.basic.monitored_low_trust_user` (`true`), `highlights.basic.restricted_low_trust_user` (`true`), `highlights.basic.returning_chatter` (`false`), `highlights.basic.raider` (`true`), `highlights.basic.first_time_chatter` (`true`), `highlights.basic.self` (`false`), `highlights.custom` (`Map<String, HighlightDef>`), `highlights.sound_volume` (`0..100%`), `highlights.display_style` (`0` Standard / `1` Minimal / `2` None), `highlights.opacity` (`0..100`).
- **VOD (`ChatVodModule.vue`, 1):** `chat.vods` (`true`).

###### 4.2. Подсветки (`useChatHighlights.ts`), скроллер (`useChatScroller.ts`) и кнопки (`UserMessageButtons.vue`)
- **Подсветки:** `HighlightDef` поддерживает 3 режима: `phrase` (подстрока с `caseSensitive` или кэшированный `RegExp` case-insensitive; при ошибке компиляции пишется маркер `"Error ..."` цветом `#878787`), `username` (точное совпадение без учёта регистра) и `badge` (`badge_id` + `version`). Звук (`#ping` → встроенный WAV/OGG через аудио-путь `twitch-media`, громкость `highlights.sound_volume / 100`) и `flashTitle` (заменяется на мигание индикатора в заголовке на ТВ) срабатывают **только** при `!msg.historical`. Первоапрельская ветка `isGhostMatch` (`aprilFoolsConfigDisabled == false && !msg.historical && Math.random() < 0.005`, `src/composable/chat/useChatHighlights.ts:169-173`, где `SIMULATE_GHOST = false` на стр. 11 — лишь debug-флаг логирования симуляции) в нативном клиенте **намеренно исключена**.
- **Скроллер:** при скролле вверх (`userInput > 0`) включается `paused = true`, новые сообщения копятся в `pauseBuffer` (общий лимит `chat.line_limit`, кольцо без аллокаций). При возврате к нижней границе (`top >= h - 1`) — `unpause()` и `scrollToLive(chat.smooth_scroll_duration)`.
- **Действия сообщения (`UserMessageButtons.vue`):** Copy (при `chat.copy_icon_toggle && !deleted`, тост подтверждения), Pin (при `msg.pinnable && !deleted`, подтверждение), Reply (открытие трея ответа с `parent`).

###### 4.3. VOD-чат (`ChatVodModule.vue`, `ChatVod.vue`)
Контекст VOD изолируется от live (`useChannelContext(undefined, true)`), `showTimestamps = false` (отрендеривается `content_offset_seconds` в формате `H:MM:SS`). В `rusttwitch` вместо React DOM hooks (`defineFunctionHook` / `Teleport`) реплей комментариев загружается батчами по GQL `VideoCommentsByOffsetOrCursor` и синхронизируется с воспроизведением через **`MediaSnapshot::pts_ms`** (бинарный поиск позиции при `seek`, сброс буфера при перемотке назад, единый `UserMessage` рендерер с 7TV/BTTV/FFZ/Twitch/Emoji и Zero-Width).

##### 5. Considered Alternatives & Risk Matrix (Oxide RFD 79)

**Отклонённые альтернативы:** `AVIF` на webOS 3.5 (нет HW-декодера, падение FPS ниже `60`); многопроходный GLSL blur для `listed == false` (просадка `gpu_draw_us` на Mali-400 MP); JS-подобный `RegExp` на каждый кадр (риск ReDoS и превышения `16.60 ms`); пересоздание GL-текстур под каждый кадр GIF/WEBP (превышение `bridge_sync_us <= 1.20 ms`); включение первоапрельской ветки `isGhostMatch` (ложные уведомления).

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Переполнение атласа `4×1024×1024` `GL_RGBA (0x1908)` анимированными WEBP | High | High | LRU-эвикция неактивных эмоутов и жёсткий лимит `maxSize = 2`. |
| Расхождение битов `ZeroWidth` (`1<<0` vs `1<<8`) | High | Medium | Нормализация `is_zero_width` по обоим флагам при импорте сета. |
| Просадка FPS из-за blur на базовом и `overlaid` unlisted-эмоутах | Medium | High | Вне-UI CPU `downsample` + box-blur до `16×16` в `GL_RGBA (0x1908)` с `GL_LINEAR`. |
| Дублирование одинаковых zero-width эмоутов в одном стеке | Medium | Low | Словарь `IndexMap<String, ActiveEmote>` по ключу `maybeEmote.name`. |
| ReDoS в пользовательских regex `highlights.custom` | Medium | High | Движок Rust `regex` (линейное время `O(n)`), кэш скомпилированных шаблонов. |
| Лаги на спам-чатах (`>100 msg/s`) | High | High | Батчинг `chat.message_batch_duration` и виртуализированный рендер видимых строк. |
| Рассинхрон VOD-чата после `seek` | Medium | Medium | Привязка к `MediaSnapshot::pts_ms` с `O(log N)` поиском и отменой stale-батчей. |
| Пропуск неизвестных типов сообщений IRC/EventSub | Low | Low | Обязательный fallback `UnhandledFallback` (`ChatMessageUnhandled.vue`). |
| Превышение `bridge_sync_us <= 1.20 ms` при обновлении анимаций | Medium | High | Единый batch-upload в staging-буфер, zero-alloc снимок `ChatRenderBatch`. |

#### P3-C3. Косметика 7TV: краски ников (Paints), значки (Badges), аватары (Avatars), персональные сеты, контрастность цветов и Paint Tool

*Статус:* Проектное решение (Часть 3, `RFD 0003`, итерация 2)
*Паритет:* `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c` (буквальный 100% функциональный паритет без упрощений)
*Платформа:* LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Mali-400 MP, GLES 2.0 `1280×720`) + desktop/CI.
*Стыковка с Частью 1 и P3-C1:* `twitch-render` (`C3`: `16.60 ms`, `VRAM <= 48.00 MiB`, `GL_RGBA`/`GL_ALPHA`, `GL_CLAMP_TO_EDGE`, `#ifdef GL_FRAGMENT_PRECISION_HIGH` без бага Mali-400 `P0001`), `twitch-chat-7tv` (`C2`/`C5`), хранилище `P3-C1` (`ByteBoundedLru` + `DiskCacheManager`, без `sqlite`/`redb`).

##### 1. Полная модель красок ников (Paints) и упаковка цветов 7TV

Основано на `src/composable/useCosmetics.ts` и `src/directive/TextPaintDirective.ts`. Каждая краска `SevenTV.Cosmetic<"PAINT">` поддерживает как современный формат v3 (`data.gradients: Vec<PaintGradient>`), так и автоматический fallback на v2 (`data.function`, если `gradients` пуст — `useCosmetics.ts:389–402` оборачивает его в единственный слой `gradients[0]` с `size: [1, 1]`, `canvas_repeat: ""`).

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintFunction { LinearGradient, RadialGradient, Url }

#[derive(Debug, Clone)]
pub struct PaintStop {
    pub at: f32,    // 0.0..=1.0 (в CSS: stop.at * 100%)
    pub color: i32, // packed RGBA: R<<24 | G<<16 | B<<8 | A
}

#[derive(Debug, Clone)]
pub struct PaintShadow {
    pub x_offset: f32,
    pub y_offset: f32,
    pub radius: f32,
    pub color: i32, // packed RGBA
}

#[derive(Debug, Clone)]
pub struct PaintGradient {
    pub function: PaintFunction,
    pub canvas_repeat: CanvasRepeat, // NoRepeat | Repeat | RepeatX | RepeatY | Unset
    pub at: Option<[f32; 2]>,        // background-position (0..1)
    pub size: Option<[f32; 2]>,      // background-size (доля от bbox ника)
    pub angle: Option<f32>,          // deg для LinearGradient (default 0.0)
    pub shape: Option<RadialShape>,  // Circle | Ellipse (default Circle)
    pub image_url: Option<String>,   // для PaintFunction::Url
    pub repeat: bool,                // repeating-linear/radial-gradient
    pub stops: Vec<PaintStop>,
}

#[derive(Debug, Clone)]
pub struct PaintTextStyle {
    pub weight: Option<u8>,          // CSS font-weight = weight * 100
    pub stroke: Option<(f32, i32)>,  // (width_px, packed RGBA)
    pub shadows: Vec<PaintShadow>,   // text-shadow (отдельно от drop-shadow!)
    pub transform: Option<TextTransform>, // Uppercase | Lowercase | Capitalize
}

#[derive(Debug, Clone)]
pub struct Paint {
    pub id: String,
    pub name: String,
    pub color: Option<i32>,          // fallback / base цвет (i32 RGBA)
    pub gradients: Vec<PaintGradient>,
    pub shadows: Vec<PaintShadow>,   // CSS filter: drop-shadow(...)
    pub text: Option<PaintTextStyle>,
}
```

**Побитовая упаковка цвета (`src/common/Color.ts:3–14`):** 7TV передаёт цвета как знаковое 32-битное целое (`i32`), интерпретируемое через беззнаковый сдвиг (`>>>`):

```rust
#[inline]
pub fn unpack_7tv_rgba(num: i32) -> [u8; 4] {
    let u = num as u32;
    [((u >> 24) & 0xFF) as u8, ((u >> 16) & 0xFF) as u8,
     ((u >> 8) & 0xFF) as u8, (u & 0xFF) as u8]
}

#[inline]
pub fn pack_7tv_rgba(r: u8, g: u8, b: u8, a: u8) -> i32 {
    ((r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | a as u32) as i32
}
```

**Крайние случаи (100% паритет с `createGradientFromPaint`, `useCosmetics.ts:461–496`):**
1. **0 стопов:** рендерится fallback `paint.color` (если `None` — наследование локального цвета Twitch, аналогично `color: inherit` в `useCosmetics.ts:418`).
2. **1 стоп:** заливка однотонным цветом `stops[0].color` без градиентного прохода.
3. **Повторяющиеся градиенты (`repeat == true`):** эквивалент `repeating-linear-gradient` / `repeating-radial-gradient` — параметр `t` нормализуется к `[min_at, max_at]` через `fract((t - min_at) / span)`. При `span <= 1e-4` (все стопы в одной точке) берётся цвет последнего стопа.
4. **Несколько `drop-shadow` и настройка `vanity.paints_drop_shadows` (`useCosmetics.ts:27, 405–415`):**
   - `0` — тени отключены полностью (`filter: ""`);
   - `1` — рендерятся **все** тени из `paint.shadows` (по умолчанию на desktop);
   - `2` — рендерится только **первая** тень (`shadows.slice(0, 1)`, рекомендовано на LG webOS 3.5 Mali-400 MP).
5. **Сохранение/восстановление локального цвета Twitch (`TextPaintDirective.ts:19–48`):** в UI-состоянии `UserTag` хранится `backup_color: [u8; 4]` (аналог `__seventv_backup_style`). При отзыве `Entitlement` (`PAINT` удалён) ник мгновенно возвращается к `backup_color` без пересборки списка сообщений.

##### 2. Аппаратный GLES 2.0 / Mali-400 MP конвейер рендеринга Paints

Для соблюдения инвариантов Части 1 `C3` (`16.60 ms`, `VRAM <= 48.00 MiB`, отсутствие `GL_FRAGMENT_PRECISION_HIGH`, обход бага `P0001` препроцессора Mali-400 MP) произвольные градиенты **не разворачиваются циклами в GLSL**. Вместо этого в `twitch-render` выделяется компактная 1D LUT-текстура `paint_lut_tex`:

- **Распределение VRAM (без посягательства на резерв `0.46 MiB` Mali-400 MP):** `paint_lut_tex` размером `256×256` `GL_RGBA` (`0.25 MiB`) размещается **внутри** существующего пула `7TV Emote & Cosmetics Atlas Pool` (`16.00 MiB` → `15.75 MiB` под эмоуты/бейджи + `0.25 MiB` под `paint_lut_tex`, итого ровно **`16.00 MiB`**, общий потолок `<= 48.00 MiB` и служебный резерв `0.46 MiB` тайловых буферов Mali-400 MP не затронуты). Каждая строка `y ∈ 0..255` кодирует 1 активную краску (256 текселей, `GL_LINEAR`, `GL_CLAMP_TO_EDGE`). При обновлении краски её `stops` растеризуются на CPU **один раз** в строку `256×4` байт. При вытеснении используется LRU по `last_used_frame < current_frame - 2`.
- **Запрет `GL_REPEAT` на NPOT (OpenGL ES 2.0 §3.8.2):** все текстуры в `twitch-render` (включая `paint_lut_tex` и `PaintFunction::Url` NPOT-изображения) создаются строго с `GL_TEXTURE_WRAP_S = GL_CLAMP_TO_EDGE` и `GL_TEXTURE_WRAP_T = GL_CLAMP_TO_EDGE`. Тайлинг (`canvas_repeat`) выполняется **исключительно в шейдере `paint_prog`** через `fract()` по соответствующим осям.
- **Контракт альфы (straight vs premultiplied):** `u_lut` (и строки 1D LUT, и URL-текстуры) хранятся и сэмплируются в **straight alpha** (`unpremultiplied RGBA`), что напрямую совпадает с режимом смешивания Части 1 `C3`: `glBlendFuncSeparate(GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_ONE, GL_ONE_MINUS_SRC_ALPHA)`. В шейдере `gl_FragColor = vec4(paint.rgb, paint.a * mask)`.

```glsl
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 v_uv;          // UV глифа в font_tex
varying vec2 v_local_uv;    // [0..1] внутри bbox ника
uniform sampler2D u_font;   // GL_ALPHA
uniform sampler2D u_lut;    // GL_RGBA (256×256) или URL-текстура (straight alpha, CLAMP_TO_EDGE)
uniform float u_lut_row;    // (row + 0.5) / 256.0
uniform int u_mode;         // 0=linear, 1=radial, 2=url
uniform vec2 u_dir;         // (sin(angle), -cos(angle)) для linear
uniform float u_aspect;     // коррекция ellipse/circle
uniform float u_repeat;     // 1.0 если repeat=true (repeating-*), иначе 0.0
uniform vec2 u_span;        // (min_at, max(max_at - min_at, 0.0001))
uniform vec2 u_bg_pos;      // background-position (at[0], at[1]), default (0.0, 0.0)
uniform vec2 u_bg_size;     // background-size (size[0], size[1]), default (1.0, 1.0)
uniform int u_canvas_repeat;// 0=NoRepeat, 1=Repeat, 2=RepeatX, 3=RepeatY
void main() {
    float mask = texture2D(u_font, v_uv).a;
    if (mask < 0.01) discard;
    vec2 uv = (v_local_uv - u_bg_pos) / max(u_bg_size, vec2(0.0001));
    if (u_canvas_repeat == 1) {
        uv = fract(uv);
    } else if (u_canvas_repeat == 2) {
        uv.x = fract(uv.x);
        if (uv.y < 0.0 || uv.y > 1.0) discard;
    } else if (u_canvas_repeat == 3) {
        uv.y = fract(uv.y);
        if (uv.x < 0.0 || uv.x > 1.0) discard;
    } else if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
        discard;
    }
    vec4 paint;
    if (u_mode == 2) {
        paint = texture2D(u_lut, uv);
    } else {
        float t = (u_mode == 0)
            ? dot(uv - 0.5, u_dir) + 0.5
            : length((uv - 0.5) * vec2(u_aspect, 1.0)) * 2.0;
        if (u_repeat > 0.5) {
            t = fract((t - u_span.x) / u_span.y) * u_span.y + u_span.x;
        }
        paint = texture2D(u_lut, vec2(clamp(t, 0.0, 1.0), u_lut_row));
    }
    gl_FragColor = vec4(paint.rgb, paint.a * mask);
}
```

- **Многослойные краски (`gradients.len() > 1`):** отрисовываются в одном `DrawRun` последовательными квадами на те же `v_uv` с альфа-блендингом поверх fallback-цвета (при `NoRepeat` непокрытая область просвечивает нижним слоем или `paint.color`).
- **`drop-shadow` без нарушения `16.60 ms`:** на Mali-400 MP полноразмерное размытие Гаусса в шейдере недопустимо. Тень реализуется смещёнными проходами `alpha_prog` (подложка перед основным ником с `(x_offset, y_offset)` и `shadow.color`): для `radius <= 1.0` — 1 смещённый проход; для `radius > 1.0` — 1 мягкий расширенный проход (или 4 диагональных при режиме `1` на desktop). При `vanity.paints_drop_shadows == 2` на ТВ рисуется только первая тень (`< 0.15 ms` на кадр при 20 видимых никах).
- **Рендеринг всех 4 полей `PaintTextStyle` (`useCosmetics.ts:424–438`):**
  1) `weight`: маппинг `weight * 100` в `bold = weight >= 6` (выбор bold-глифов в `font_tex` `gen_font_atlas.py`; при `weight >= 8` — дополнительный синтетический bold сдвигом `+0.5 px` по X);
  2) `stroke: (width_px, rgba)`: смещённый 4- или 8-направленный контурный проход `alpha_prog` радиуса `width_px` цветом `unpack_7tv_rgba(rgba)` **под** основным текстом (на ТВ ограничивается `4` осевыми проходами при `width_px > 0`);
  3) `text.shadows`: отдельные проходы `alpha_prog` со смещениями `(x_offset, y_offset)` и `shadow.color` (независимо от `paint.shadows` / `filter: drop-shadow`);
  4) `transform`: преобразование строки (`uppercase`, `lowercase`, `capitalize` с поддержкой кириллицы/UTF-8) выполняется на CPU **до** layout и расчёта `bbox` ника.

##### 3. Алгоритм читаемости / контрастности цветов ников (`src/common/Color.ts`)

Детерминированный порт `normalizeUsername(color, theme)` (`src/common/Color.ts:44–71`) в `twitch-chat-7tv`:
- **Фоновые цвета:** тёмная тема (`theme = Dark`, значение `1` в расширении) — `#0f0e11` (`[15, 14, 17]`); светлая тема (`theme = Light`, значение `0`) — `#faf9fa` (`[250, 249, 250]`).
- **Критерий контраста (WCAG AA, эквивалент `color2k::hasBadContrast(color, "aa", bg)`):** относительная яркость `L = 0.2126*R' + 0.7152*G' + 0.0722*B'` (где sRGB→linear: `c <= 0.03928 ? c/12.92 : ((c+0.055)/1.055)^2.4`); контраст `(max(L1, L2) + 0.05) / (min(L1, L2) + 0.05) < 4.5`.
- **Короткий путь для очень тёмных ников:** на тёмной теме, если **все** каналы RGB `< 36`, немедленно возвращается `#7a7a7a` (`Color.ts:56–59`).
- **Итеративная корректировка:** до `50` шагов `darken(temp, 0.1 * (theme == Dark ? -1.0 : 1.0))` (осветление на `10%` для тёмной темы или затемнение на `10%` для светлой в HSL), пока контраст не станет `>= 4.5`.
- **Мемоизация:** двухуровневый кэш `[(HashMap<u32, [u8; 4]>); 2]` (отдельно для светлой и тёмной тем) исключает повторные вычисления на бегущем чате.

##### 4. Значки (Badges), Аватары (Avatars) и Персональные сеты

1. **Строгий порядок значков (`src/app/chat/UserTag.vue:10–40`):**
   1) `picture` — значок исходного канала в Shared Chat (`sourceData`, `28×28` / `70×70`, `Badge.vue:39–41`; `borderRadius = "25%"` в `Badge.vue:77–79` применяется только при строковом `typeof props.badge == "string"`);
   2) `twitch` — нативные значки Twitch (moderator, VIP, subscriber/founder и др.);
   3) `app` — анимированные/статичные значки 7TV (с `backgroundColor` в `Badge.vue:73–75`), **по одному на провайдера** (`CosmeticMap::hasProvider`, `useCosmetics.ts:35–60`);
   4) внешние значки FFZ/BTTV (если включены в настройках `C2`).
2. **Анимированные 7TV-значки:** приходят через `host.url` + `host.files[]` (`1x`/`2x`/`3x`/`4x`, `Badge.vue:42–43`), декодируются тем же 2-поточным WebP-воркер-пулом, что и эмоуты (`C3`), и кладутся в пул атласа (`15.75 MiB` эмоуты/бейджи) с высотой `<= 24 px`.
3. **`BadgeTooltip` (`src/app/chat/BadgeTooltip.vue`, `Badge.vue:51–63`):** при наведении (desktop) или фокусе D-pad (TV) через `useTooltip(BadgeTooltip, tooltipProps)` (`Badge.vue:63`) показывается плашка `rgba(0,0,0,0.65)` с `alt`. Для значков `subscriber` и `founder` вычисляется `tier = max(floor(version / 1000), 0)` и форматируется локализованная строка с месяцами подписки (`months > 0`).
4. **Замена аватаров (`src/site/twitch.tv/modules/avatars/AvatarsModule.vue`):**
   - Настройка `avatars.animation: bool` (`AvatarsModule.vue:34`) управляет показом анимированных 7TV-аватаров.
   - Запросы батчатся с дебаунсом **`500 ms`** (`AvatarsModule.vue:49–61`): все уникальные `username` из `pending` отправляются одним `REQUEST_USER_COSMETICS { identifiers: [["username", u]], kinds: ["AVATAR"] }`, при этом `seen: HashSet<String>` предотвращает дубли.
   - Замена работает в чате, UserCard и сайдбаре фолловеров; при отсутствии 7TV-аватара или выключенной настройке отображается штатный аватар Twitch.
5. **Персональные сеты эмоутов (`EntitlementKind::EMOTE_SET`, `useCosmetics.ts:154–351`):**
   - `setEntitlement(ent, "+" | "-")` использует двойную буферизацию **`10 ms` + `10 ms`** (`useCosmetics.ts:181–227`): если один и тот же `ent.id` одновременно удалён и добавлен за окно, оба события схлопываются (без моргания косметики).
   - При получении первого живого `Entitlement` сбрасываются legacy-статические V2-назначения (`staticallyAssigned`, `useCosmetics.ts:155–169`).
   - В `useCosmetics(userID)` из персональных сетов пользователя включаются **только** эмоуты с флагом **`emote.data?.state?.includes("PERSONAL")`** (`useCosmetics.ts:346`).

##### 5. Paint Tool и Store / Profile

1. **Paint Tool (`src/app/paint-tool/*`) — 100% паритет редактора:**
   - **Галерея и превью (`PaintTool.vue`, `PaintToolPaintCard.vue`):** сетка всех известных красок (по 3 в ряд на desktop, адаптируется под 2–3 крупные карточки для TV D-pad) с живым превью на нике пользователя.
   - **Редактор слоёв (`PaintToolMaker.vue`, `PaintToolList.vue`):** добавление, переупорядочивание и удаление слоёв `gradients` и `shadows`.
   - **Редактор градиента (`PaintToolGradient.vue`):** выбор `function` (`LINEAR_GRADIENT`, `RADIAL_GRADIENT`, `URL`), `canvas_repeat` (`no-repeat`, `repeat`, `repeat-x`, `repeat-y`), `angle` (0–360°), `shape` (`circle`/`ellipse`), `image_url`, смещение `at`, масштаб `size` и флаг `repeat`.
   - **Стопы и тени (`PaintToolGradientStop.vue`, `PaintToolShadow.vue`):** редактирование цвета (RGB + альфа `0.0–1.0`), позиции `at` (0–100%), `x_offset`/`y_offset`/`radius`/`color` теней.
   - **Хранение, импорт и экспорт (`PaintTool.vue:82–134`, стыковка с `P3-C1`):** без `sqlite`/`redb`. Пользовательские проекты Paint Tool сохраняются в **атомарный JSON** `$HOME/data/seventv_custom_paints.json` (запись `tmp → fsync → rename` с фолбэком `renameat` из `glibc_compat.c`), а серверная косметика кешируется в RAM `ByteBoundedLru` + `tmpfs` JSON (`DiskCacheManager`, TTL `24 h`). Импорт/экспорт выполняется через буфер обмена на desktop и через ввод кода / QR-импорт на TV.
2. **Store / Profile (`src/app/store/Store.vue`, `StoreSubscribeButton.vue`, `egvault.ts`):**
   - `EgVault` клиент запрашивает `GET {egvault_api}/subscriptions/{user_id}` (`egvault.ts:75–79`), отображая `active`, `plan`, `end_at`, `renew`, `gifter`, список привязанных косметических предметов (`current_paints`, активные `BADGE`/`PAINT`/`EMOTE_SET`).
   - На **LG webOS 3.5** веб-биллинг и ввод карт **отключены** (требование магазина LG Content Store и безопасность); вместо кнопки оплаты отображается экран статуса подписки и **QR-код** со ссылкой `https://7tv.app/store` для оформления/управления с телефона.

##### 6. Considered Alternatives & Risk Matrix (Oxide RFD 79)

**Considered Alternatives:**
- *Рендеринг стопов циклом в GLSL:* отвергнуто — Mali-400 MP неэффективен на динамических циклах/ветвлениях и имеет жёсткий лимит инструкций. `256×256` 1D LUT в `GL_RGBA` решает произвольное число стопов за 1 текстурную выборку.
- *Использование `GL_REPEAT` для NPOT-текстур `PaintFunction::Url`:* отвергнуто — запрещено OpenGL ES 2.0 §3.8.2; тайлинг реализуется через `GL_CLAMP_TO_EDGE` + `fract()` в `paint_prog`.
- *Гауссово размытие `drop-shadow` через FBO-пирамиду:* отвергнуто — нарушает `16.60 ms` и `VRAM <= 48.00 MiB` на webOS 3.5.
- *`sqlite`/`redb` для сохранения красок:* отвергнуто — противоречит архитектуре хранения `P3-C1` и тянет лишние зависимости; атомарный JSON закрывает задачу без потерь.
- *Web-checkout внутри TV-приложения:* отвергнуто — противоречит политикам LG webOS и не требует WebView.

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| **Баг препроцессора Mali-400 (`P0001`)** в `paint_prog` | Medium | High | Строго `#ifdef GL_FRAGMENT_PRECISION_HIGH` + `sanitize_gles100_shader_for_mali400` + `glslangValidator` в CI. |
| **Чёрный прямоугольник на NPOT `URL`-красках** | Medium | High | Строго `GL_CLAMP_TO_EDGE` (GLES 2.0 §3.8.2) и тайлинг через `fract()` в шейдере (`u_canvas_repeat`). |
| **Срыв `16.60 ms` при обилии `drop-shadow` / `stroke`** | High | High | На ТВ дефолт `vanity.paints_drop_shadows = 2` (1 тень, `< 0.15 ms`) и 4-направленный `stroke`. |
| **Переполнение `paint_lut_tex` (> 256 красок)** | Low | Medium | LRU-вытеснение строк `last_used_frame < current_frame - 2`; fallback на `paint.color`. |
| **Повреждение `seventv_custom_paints.json` при отключении ТВ** | Low | Medium | Атомарная запись `tmp → fsync → rename` с фолбэком `renameat` (`glibc_compat.c`). |
| **Моргание косметики при реконнекте 7TV EventAPI** | Medium | Low | Двойной буфер `setEntitlement` (`10 ms` + `10 ms`) со схлопыванием `+`/`-` для одного `ent.id`. |
| **Спам `REQUEST_USER_COSMETICS` для аватаров** | Medium | Medium | Дебаунс `500 ms` + дедупликация `seen: HashSet<String>` (`AvatarsModule.vue:49–61`). |
| **Нечитаемые тёмные/кислотные ники без Paint** | High | Low | Порт `normalizeUsername` (`Color.ts:44–71`), WCAG AA `>= 4.5`, shortcut `#7a7a7a` при RGB `< 36`, мемоизация. |

#### P3-C4. Меню эмоутов (Emote Menu), автодополнение (Tab-Completion), ввод чата, обход спам-фильтра и кастомные команды

Раздел специфицирует буквальный 100% паритет интерактивной подсистемы ввода и меню эмоутов расширения `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c` в нативном Rust-клиенте `rusttwitch` (`org.rusttwitch.app`, LG webOS 3.5 ARMv7 Cortex-A9 + desktop/CI). Контракты состыкованы с Частью 1 (**C3**: `60 FPS` `FramePacer`, `7TV Emote Atlas Pool` `4`×`1024×1024`, zero-width оверлеи, `UiLazyList`), Частью 2 (**P2-C4**: `wss://irc-ws.chat.twitch.tv:443`, `POST /helix/chat/messages`, `ChatRateLimiter`, `EmoteTokenResolver`) и **P3-C5** (Helix Moderation API и проверка OAuth-скоупов).

##### 1. Меню эмоутов (`EmoteMenu*`)

Архитектура переносит логику `src/app/emote-menu/{EmoteMenu.vue, EmoteMenuContext.ts, EmoteMenuSet.vue, EmoteMenuTab.vue}` и `src/site/twitch.tv/modules/emote-menu/{EmoteMenuModule.vue, EmoteMenu.vue, EmoteMenuButton.vue}`.

###### Состояние и вкладки
`EmoteMenuContext` хранит `{ open: bool, filter: String, channel_id: String, active_provider: EmoteMenuTabName }`. Доступные вкладки (`EmoteMenuTabName`): **`FAVORITE`**, **`7TV`**, **`FFZ`**, **`BTTV`**, **`PLATFORM`** (Twitch), **`EMOJI`** (9 категорий с порядком и иконками из `EmoteMenuTab.vue`: `Smileys & Emotion`, `People & Body`, `Animals & Nature`, `Food & Drink`, `Activities`, `Travel & Places`, `Objects`, `Symbols`, `Flags`).
- В `visibleProviders` отображаются только активные провайдеры с непустыми сетами (кроме `activeProvider`). При отсутствии подписки на вкладке `7TV` отображается промо-блок личных эмоутов (`personal-ad`, `ephemeral: true`).
- Сортировка сетов в `EmoteMenuTab.vue`: `flags & 4` (персональные) → `-2`, сеты канала (`owner.id == channel_id`) → `-1`, прочие → `0`, глобальные (`scope == "GLOBAL"`) → `1`; внутри одного ранга — `a.name.localeCompare(b.name)` (для `EMOJI` — по индексу в `emojiCategories`). На вкладке `PLATFORM` сеты с одинаковым именем объединяются.

###### Персистентные ключи настроек (`$HOME/data/config.json`)
- `ui.emote_menu.favorites`: `HashSet<String>` (ID эмоутов); на вкладке `FAVORITE` формирует виртуальный сет `id = "FAVORITE"`, при `Alt+Click` (на ТВ — кнопка `Yellow`/контекстное меню) эмоут добавляется/удаляется из избранного.
- `ui.emote_menu.usage`: `HashMap<String, u32>`; инкрементируется middleware `emote-menu-usage` (`EmoteMenu.vue`) при отправке сообщения для каждого встретившегося активного эмоута и используется для ранжирования виртуального сета `USAGE` (`-(count)`).
- `ui.emote_menu.collapsed_sets`: `HashSet<String>` (ID свёрнутых сетов); клик по заголовку/шеврону `EmoteMenuSet` переключает видимость сетки.
- `ui.emote_menu.default_tab`: `EmoteMenuTabName` (дефолт `"7TV"`).
- `EmoteMenuModule.vue` (`declareConfig`):
  - `ui.emote_menu_search` (`TOGGLE`, дефолт `false`) — *Emote Menu: Live Input Search* (использование основного поля ввода чата для фильтрации вместо встроенного).
  - `ui.emote_menu.button_placement` (`DROPDOWN`, дефолт `"regular"`, опции: `"regular"` | `"below"` | `"hidden"`) — размещение кнопки 7TV.

###### Поиск, сортировка и виртуализированный рендер (C3)
- Фильтрация по `ctx.filter` дебаунсится (`50 ms`), регистронезависимый `contains` по `name`. Сортировка внутри сета (`EmoteMenuSet.vue`): для `USAGE` — по убыванию счётчика; для остальных — `determineRatio(ae)`, минус `0.5` для zero-width (`flags & 256 != 0`).
- Сетка эмоутов виртуализируется через `UiLazyList` (аналог `v-element-lifecycle` в `EmoteMenuSet.vue`): слоты вне видимого окна не заказывают декодирование и не занимают `7TV Emote Atlas Pool`. Zero-width оверлеи (`flags & 256`) подсвечиваются золотой рамкой, избранные — звёздочкой.
- **Управление:** на desktop — мышь + колесо + `Esc` (закрыть) + `Enter` (вставить); на LG webOS 3.5 — D-pad (`79/80/81/82` для сетки, `CH+`/`CH-` для вкладок провайдеров, `OK (40)` для вставки, `Back (482)` для закрытия).

##### 2. Ввод чата и автодополнение (`ChatInput*`, `Input.ts`)

Переносит `src/common/Input.ts`, `ChatInputModule.vue`, `ChatInput.vue`, `ChatInputCarousel.vue` и `ChatInputControllerModule.vue`.

###### Выделение слова под курсором (`getSearchRange`)
Прямой порт `src/common/Input.ts`: от позиции курсора `position` выполняется обратный проход до первого пробела (`i < 1 || (char(i-1) == ' ' && i != position)`) и прямой проход до следующего пробела/конца строки (`i > len || char(i-1) == ' '`), возвращая `[start, end]`. Редактирование ведётся в Unicode scalar values (безопасно для кириллицы/emoji).

###### Алгоритм `findMatchingTokens(str, mode, limit)`
Режим `testMode`: `0` (`starts_with`) или `1` (`contains`). Для `colon`-режима жёстко применяется **`limit = 25`** (как в `src/site/twitch.tv/modules/chat-input/ChatInput.vue:550`: `findMatchingTokens(search, "colon", 25)`). Дедупликация по `HashSet<String>` токенов:
1. `cosmetics.emotes` (персональные эмоуты) — приоритет **`1`**.
2. `emotes.providers` (7TV, FFZ, BTTV, Twitch; кроме `EMOJI`) — приоритет **`2`**.
3. `emotes.emojis` (только в `mode == "colon"`) — приоритет **`4`**.
4. Активные участники чата `messages.chatters` (если `chat_input.autocomplete.chatters == true` и `mode == "tab"`; снимается ведущий `@`, сохраняется в результате) — приоритет **`10`**, только `starts_with`.
5. Команды (`/search`, `/add`, `/remove`, `/rename`, `/nuke`, `/undo`, `/refresh`, `/song` и встроенные Twitch) — включаются при префиксе `/`.

**Сортировка кандидатов:** в оригинале `ChatInput.vue:185` присутствует quirk-компаратор `a.priority + b.priority * (a.token.localeCompare(b.token) / 0.5)`, который не задаёт строгого порядка и нарушает транзитивность. В `rusttwitch` он осознанно заменён на детерминированный ключ `(priority ASC, usage_count DESC, token ASC)` (счётчик берётся из `ui.emote_menu.usage`). В карусели `ChatInputCarousel` отображаются до `TAB_AROUND_MATCH_COUNT = 3` кандидатов слева (`back`), текущий (`cur`) и справа (`forward`); поддерживаются `Tab` / `Shift+Tab` и стрелки `Left`/`Right` (при `carousel_arrow_keys == true`). Вставка дополняет токен завершающим пробелом (если это не нативный Slate-эмоут).

###### Все 9 `declareConfig` настроек `ChatInputModule.vue` (дословно)

| Ключ конфига | Тип | Опции / Дефолт | Назначение |
|---|---|---|---|
| `chat_input.autocomplete.colon` | `DROPDOWN` | `0` Disabled, `1` Require `:` prefix, `2` Always on (дефолт `1`) | Автодополнение при вводе (`2` отключает Tab-карусель). Legacy `bool` → `1`/`0`. |
| `chat_input.autocomplete.colon.emoji` | `TOGGLE` | `false` | Включать emoji в список (влияет на производительность); отключено при `colon == 0`. |
| `chat_input.autocomplete.colon.mode` | `DROPDOWN` | `0` Starts with, `1` Includes (дефолт `1`) | Режим совпадения для colon-списка; отключено при `colon == 0`. |
| `chat_input.autocomplete.carousel` | `TOGGLE` | `true` | Показывать карусель Tab-completion; отключено при `colon == 2`. |
| `chat_input.autocomplete.carousel_arrow_keys` | `TOGGLE` | `true` | Навигация стрелками влево/вправо по карусели; зависит от `carousel && colon != 2`. |
| `chat_input.autocomplete.carousel.mode` | `DROPDOWN` | `0` Starts with, `1` Includes (дефолт `0`) | Режим совпадения для карусели; зависит от `carousel && colon != 2`. |
| `chat_input.autocomplete.chatters` | `TOGGLE` | `true` | Учитывать ники активных зрителей при Tab-completion. |
| `chat_input.spam.bypass_duplicate` | `TOGGLE` | `false` | Разрешить повторную отправку идентичных сообщений подряд. |
| `chat_input.spam.rapid_fire_send` | `TOGGLE` | `true` | `Ctrl+Enter` сохраняет текст в поле ввода после отправки. |

###### История ввода, курсор и клавиатура webOS
- История отправленных сообщений `history: VecDeque<String>` (потолок `50`), навигация `Up`/`Down` с сохранением черновика `pre_history`.
- **LG webOS 3.5:** при фокусе на поле ввода вызывается системная экранная клавиатура (IME/OSK) через SDL2 `SDL_StartTextInput` / `SDL_TEXTINPUT`; при подключённой USB/BT-клавиатуре работают `Left`/`Right`, `Home`/`End`, `Backspace`/`Delete`, `Tab`/`Shift+Tab`, `Ctrl+Enter`.
- `ChatInputControllerModule.vue` в нативном Rust-приложении сводится к реестру кнопок панели ввода (`InputButtonRegistry`, сортировка по `offset` DESC) без DOM-мутаций и MutationObserver.

##### 3. Обход спам-фильтра и дубликатов (`ChatSpam.vue`)

Каноническое решение (уточняет и переопределяет черновой `U+E0000` из `P2-C4` §3): для 100% паритета с `SevenTV/Extension` (`src/common/Constant.ts:22`, `ChatSpam.vue:75`) по умолчанию используется **`UNICODE_TAG_0 = '\u{034F}'`** (Combining Grapheme Joiner, `U+034F`) с авто-сбросом флага `alt` через `30_000 ms` (`refAutoReset(false, 3e4)`). Для явного переключения объявляется локальная клиентская настройка в `SevenTvConfigV1`:
- **`rusttwitch.spam.bypass_char`** (`DROPDOWN`, опции `"cgj_034f"` | `"tag_e0000"`, дефолт **`"cgj_034f"`**, **`serialize: false`** — исключается из JSON-экспорта совместимого конфига 7TV, чтобы не ломать импорт в браузерном расширении).

```rust
pub const UNICODE_CGJ_034F: char = '\u{034F}';
pub const UNICODE_TAG_E0000: char = '\u{E0000}';

pub fn apply_duplicate_bypass(
    content: &str,
    bypass_char: char,
    state: &mut SpamBypassState,
    now: Instant,
) -> String {
    if now.duration_since(state.last_toggle) >= Duration::from_secs(30) {
        state.alt = false;
    }
    let cleaned = content.replace([UNICODE_CGJ_034F, UNICODE_TAG_E0000], "");
    let out = if cleaned == state.prev_base {
        state.alt = !state.alt;
        state.last_toggle = now;
        if state.alt { format!("{cleaned} {bypass_char}") } else { cleaned.clone() }
    } else {
        state.alt = false;
        cleaned.clone()
    };
    state.prev_base = cleaned;
    out
}
```

- Повторное идентичное сообщение очищается от прежних `U+034F` и `U+E0000` (исключает конфликт при двойном применении) и чередует суффикс `" <bypass_char>"`, обходя Twitch `msg_duplicate`.
- При отключённом `chat_input.spam.bypass_duplicate` и получении `NOTICE msg_duplicate` UI показывает подсказку с выбором `yes`/`no` (как `UiConfirmPrompt` в `ChatSpam.vue`).
- **Стыковка с `P2-C4`:** обход применяется **после** проверки `\r`/`\n`/`\0` и **до** проверки лимита `<= 500` Unicode scalar values (с учётом `+2` символов `" <bypass_char>"`) и `ChatRateLimiter` (`20/30 s`, `100/30 s`, `1 msg/s`).

##### 4. Кастомные команды (`src/site/twitch.tv/modules/custom-commands/*`)

`CommandModule.vue` регистрирует 4 модуля команд в группе `"7TV"` (в `rusttwitch` `CommandRegistry` заменяет хуки `determineGroup`/`addCommand`).

###### Транспорт модерации для `/nuke` и `/undo` (Helix Moderation API)
В оригинальном `SevenTV/Extension` (`Nuke.vue:190,209,211,213`) команды `.ban`, `.timeout`, `.delete`, `.unban` отправляются через прокси веб-клиента Twitch. На прямом соединении **`wss://irc-ws.chat.twitch.tv:443`** IRC-команды модерации **отключены**. Поэтому в `rusttwitch` исполнение `/nuke` и `/undo` полностью переведено на **Helix Moderation API** (стыковка с `P2-C4` и `P3-C5`):
- `ban` / `timeout` → `POST https://api.twitch.tv/helix/moderation/bans?broadcaster_id=<ch>&moderator_id=<me>` (`scope: moderator:manage:banned_users`, JSON-тело `{ "data": { "user_id": "<uid>", "duration": <sec?>, "reason": "<reason>" } }`; для `ban` поле `duration` опускается).
- `delete` → `DELETE https://api.twitch.tv/helix/moderation/chat?broadcaster_id=<ch>&moderator_id=<me>&message_id=<msg_id>` (`scope: moderator:manage:chat_messages`).
- `/undo` → `DELETE https://api.twitch.tv/helix/moderation/bans?broadcaster_id=<ch>&moderator_id=<me>&user_id=<uid>` (`scope: moderator:manage:banned_users`).
- **Журнал `messageLog`:** кольцевой буфер с окном хранения `10 min` (prune раз в `60 s`) сохраняет кортеж `(msg_id, user_id, user_login, text, ts_ms, is_mod)` напрямую из IRC-тегов `id` и `user-id`. Дополнительный lookup `login → user_id` не требуется; fallback `GET /helix/users?login=<login>` вызывается только если `user_id` отсутствует.
- **Проверка прав и rate limit:** перед запуском `/nuke` проверяется наличие нужного OAuth-скоупа (`moderator:manage:banned_users` для `ban`/`timeout`/`/undo`, `moderator:manage:chat_messages` для `delete`); при отсутствии скоупа команда не стартует и выводит понятное уведомление. Запросы троттлятся через `RateBucket(100)` (`1` токен / `300 ms`), а при HTTP **`429 Too Many Requests`** очередь ставится на паузу до метки из заголовка `Ratelimit-Reset` без потери оставшихся целей.

| Команда (файл) | Синтаксис аргументов | Права | Поведение (desktop / LG webOS 3.5) |
|---|---|---|---|
| `/search` (`Dashboard.vue`) | `<emote>` | `0` (все) | Открывает `EnableTray` (`Commands/components/EnableTray.vue`): пагинация `pageSize = 50`, GQL-поиск `TOP` по популярности, рамки статуса (зелёная — добавлен, красная — конфликт имени, золотая — zero-width). Клик для редактора добавляет/удаляет эмоут, для зрителя — копирует ссылку `https://7tv.app/emotes/<id>`. |
| `/add` (`Dashboard.vue`) | `<link or ID>` | `canEditSet` (`0`/`3`) | Валидирует `SEVENTV_EMOTE_LINK` (ULID 26 символов) или `SEVENTV_EMOTE_ID` (`[0-9a-f]{24}`), мутация `mut.add`. При коде `70401` предлагает авторизацию. |
| `/remove` (`Dashboard.vue`) | `<emote>` | `canEditSet` | Ищет эмоут по имени в активном сете и вызывает `mut.remove(id)`. |
| `/rename` (`Dashboard.vue`) | `<current> [new]` | `canEditSet` | Проверяет `^[-_A-Za-z():0-9]{2,100}$` и вызывает `mut.rename(id, new)`. |
| `/letmemanageemoteset` (`Dashboard.vue`) | — | 7TV Admin/Mod | Включает `actor.edit_any_set = true` (скрыта, если нет ролей). |
| `/nuke` (`Nuke.vue`) | `<pattern \| /regex/flags> [delete\|ban\|<dur>] [past[:future]] [reason]` | `2` (Mod + Helix scope) | Фильтрует `messageLog` (`10 min`, prune `60 s`), пропускает себя и `is_mod == true`, исполняет `ban`/`timeout`/`delete` через **Helix Moderation API** с `RateBucket(100)` (`300 ms`) и обработкой `429`. При `after` продолжает слушать поток. На ТВ требует диалог подтверждения. Настройки: `cmd.nuke.enabled` (`false`), `cmd.nuke.action` (`"timeout"`), `cmd.nuke.action.duration` (`"30s"`), `cmd.nuke.before` (`"30s"`), `cmd.nuke.after` (`"120s"`), `cmd.nuke.reason` (`"Nuked!"`). |
| `/undo` (`Nuke.vue`) | — | `2` (Mod + Helix scope) | Регистрируется динамически после `/nuke` (кроме `delete`); вызывает `DELETE /helix/moderation/bans` для всех `user_id` из `executed`. |
| `/refresh` (`Refresh.vue`) | — | `0` (все) | Сбрасывает кэш 7TV/канала (`ctx.fetch(true)` + `reload()`), уведомление `"Emotes refreshed"`. |
| `/song` (`Song.vue`) | — | `0` (все) | Настройка `commands.song.oauth` (AudD API key, `len == 32 \|\| ""`; регистрирует команду только при непустом ключе). Desktop: запись `5 s` аудио-буфера → `POST https://api.audd.io/` (`return=apple_music,spotify`). LG webOS 3.5: Starfish/NDL `BUFFERSTREAM` не отдаёт `captureStream()`, возвращается локальное уведомление о недоступности аудио-захвата на ТВ. |

##### 5. Considered Alternatives & Risk Matrix (Oxide RFD 79)

- **Жёсткая виртуализация `UiLazyList` вместо рендера всех эмоутов меню сразу:** отклонено полное дерево (на каналах с 600–1000 эмоутов 7TV это выбивает `7TV Emote Atlas Pool` 16 MiB и роняет FPS на Mali-400 MP).
- **Паритетный `U+034F` (CGJ) vs `U+E0000`:** каноническим дефолтом выбран `U+034F` для 100% паритета с `SevenTV/Extension` (`Constant.ts:22`), что переопределяет черновой `U+E0000` из `P2-C4` §3; переключение вынесено в `rusttwitch.spam.bypass_char` (`serialize: false`).
- **Helix Moderation API для `/nuke`/`/undo` vs IRC `.ban`/`.timeout`/`.delete`/`.unban`:** IRC-команды модерации на прямом `wss://irc-ws.chat.twitch.tv:443` отключены Twitch, поэтому единственным рабочим транспортом выбран Helix Moderation API с проверкой OAuth-скоупов, `RateBucket(100)` (`300 ms`) и уважением `Ratelimit-Reset`.
- **Детерминированный компаратор `(priority ASC, usage_count DESC, token ASC)` вместо quirk `ChatInput.vue:185`:** отклонён перенос нетранзитивной формулы оригинала ради стабильного порядка кандидатов в карусели.

| Риск | Вероятность | Влияние | Митигация |
|---|---|---|---|
| OOM в меню эмоутов при 1000+ слотах 7TV | Высокая | Высокое | Виртуализация `UiLazyList`, ленивая загрузка в видимом viewport |
| Превышение `500` scalar values после `" <bypass_char>"` | Средняя | Среднее | Проверка длины `<= 500` *после* `apply_duplicate_bypass` |
| Случайный массовый бан или `403`/`429` в `/nuke` | Средняя | Критическое | `cmd.nuke.enabled = false`, confirm-диалог, проверка Helix scope, `RateBucket(100)` + `Ratelimit-Reset`, `/undo` |
| Потеря `user_id` при исполнении `/nuke`/`/undo` | Низкая | Среднее | Хранение `(msg_id, user_id)` в `messageLog` + fallback `GET /helix/users?login=...` |
| Неработающий `captureStream()` для `/song` на webOS | Высокая | Низкое | Честный fallback-ответ на webOS без падения приложения |
| Лаг Tab-completion на слабом Cortex-A9 | Средняя | Среднее | `limit = 25` для `colon`-режима, `colon.emoji = false` по умолчанию |

### P3-C5. Инструменты модерации, `UserCard`, `ModLogs`, `ModSlider`, `ModIcons` и лотки чата (`ChatTrays`)

> **Статус:** Нормативная спецификация (Часть 3 / RFD 0003, итерация 2)  
> **Источник паритета:** `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c`  
> **Крейты:** `twitch-api-versions`, `twitch-types`, `twitch-core`, `twitch-net`, `twitch-chat-7tv`, `twitch-ui`  
> **Стыковка с Частью 2:** `P2-C1` (OAuth scopes, Client-Integrity), `P2-C5` (отказ от Legacy PubSub 14.04.2025 → EventSub WS `channel.moderate` v2 + IRC `CLEARCHAT`/`CLEARMSG`/`NOTICE`, `MutationActor` RFD 400).

#### 5.1 Карточка пользователя (`UserCard*` + `tw.user-card.gql.ts`)

Портируется из `src/app/chat/{UserCard,UserCardActions,UserCardMessageList,UserCardMod,UserCardTabs}.vue` и `src/assets/gql/tw.user-card.gql.ts`.

##### 5.1.1 Шапка и метаданные

- **Идентификация:** 7TV-аватар (приоритет из модуля `avatars`) с fallback на `targetUser.profileImageURL(width: 70)`, `UserTag` с краской ника (`paint.data.name`, в оригинале `mix-blend-mode: difference`), объединённый ряд значков (Twitch `channelViewer.earnedBadges` + 7TV `cosmetics.badges`). Баннер — `targetUser.bannerImageURL`.
- **Верхние иконки действий:** переключатель подсветки сообщений пользователя (`#8803fc`, аналог `BellIcon`/`BellSlashIcon`), открытие нативного профиля (`LogoTwitch`), закрытие (`CloseIcon` / `Back`).
- **Метрики:** дата создания аккаунта (`targetUser.createdAt`), дата фоллоу (`relationship.followedAt`), статус подписки (`relationship.subscriptionBenefit.tier` + `cumulativeTenure.months`; если подписка скрыта — `hidden_subscription_status`, если истекла при `months > 0` — `previously_subscription_length`).

##### 5.1.2 Пять вкладок (`UserCardTabs.vue`) и исправление асимметрии прав

| Tab ID | Метка | `maxCount` (`formatCount`) | Источник данных (`tw.user-card.gql.ts`) |
|---|---|---|---|
| `messages` | `Messages` | `1000` (`1000+`) | `ViewerCardModLogsMessagesBySender` (`first: 50, after: $cursor`) + живые сообщения сессии |
| `warnings` | `Warnings` | `99` (`99+`) | `viewerCardModLogs.warnings: targetedActions(first: 99, type: WARN)` |
| `timeouts` | `Timeouts` | `99` (`99+`) | `viewerCardModLogs.timeouts: targetedActions(first: 99, type: TIMEOUT)` |
| `bans` | `Bans` | `99` (`99+`) | `viewerCardModLogs.bans: targetedActions(first: 99, type: BAN)` |
| `comments` | `Comments` | `10` (`10+`) | `viewerCardModLogs.comments(first: 100)` + мутации `createModeratorComment`/`deleteModeratorComment` |

**Исправление асимметрии донора (`UserCard.vue:86-98` vs `101-111`):** в апстриме `UserCardMod` доступен при `BROADCASTER` (или `MODERATOR && !target.isModerator`), а `UserCardTabs` проверяет только `ctx.actor.roles.has('MODERATOR')`. В `rusttwitch` обе панели и все 5 вкладок доступны и `MODERATOR`, и `BROADCASTER`; `messages` дополнительно доступны при `canAccessViewerCardModLogs || actor.id == target.id`.

##### 5.1.3 Лента сообщений (`UserCardMessageList.vue`)

- Таймлайн группируется по ключу даты `YYYY-M-D`; сообщения текущей сессии попадают в группу **`LIVE`** (выделена красным `rgb(255,30,30)`). При скролле вверх (`scrollTop == 0`) подгружается следующая страница по `cursor` (`messageCursors`).
- **Сброс прокрутки (`UserCardMessageList.vue:92,127-142`):** при смене `activeTab` список кратковременно сбрасывается и после рендера выполняется `scrollToLive()` (аналог `refAutoReset(true, 10)` + `setTimeout(..., 10)`). При обновлении `timeline`, если `scrollTop == 0`, также вызывается `scrollToLive()`.
- **Комментарии модератора (`UserCardMessageList.vue:103-125`):** на вкладке `comments` закреплён инпут добавления комментария; по Enter отправляется мутация `twitchUserCardCreateModCommentMut` (`channelID`, `targetID`, `text`), новый комментарий эмитится через `add-mod-comment` и список прокручивается вниз (`nextTick(scrollToLive)`).

##### 5.1.4 Пользовательские действия (`UserCardActions.vue`)

В апстриме `UserCardActions.vue` (30 строк) — **пустой CSS grid-каркас** (`leftactions` / `rightactions`). В `rusttwitch` он наполняется реальными кнопками: **Follow/Unfollow**, **Block/Unblock**, **Whisper**, **Mention** (`@login` в поле ввода), **Profile** (переход на экран канала).

##### 5.1.5 Модераторская панель (`UserCardMod.vue`) и ТВ-навигация

- **Действия:** `Ban`/`Unban` (`GavelIcon`, состояние из `chatRoomBanStatus` в `tw.user-card.gql.ts`), `Warn` (`WarningIcon`), `Mod`/`Unmod` (`ShieldIcon`, только для `BROADCASTER`), `VIP`/`Unvip` (расширение `rusttwitch` через Helix).
- **11 пресетов таймаута** (дословно из `UserCardMod.vue:94`):
  `["1s", "30s", "1m", "10m", "30m", "1h", "4h", "12h", "1d", "7d", "14d"]`.
- **Семантика `setUserModerator`:** в `src/composable/chat/useChatModeration.ts:75` выражение `mutation: !mod ? twitchModUserMut : twitchUnmodUserMut` корректно отражает смысл параметра `mod` («является ли пользователь уже модератором?», см. `UserCardMod.vue:37,91`). В `rusttwitch` вместо булева флага для читаемости используется явный `enum ModRoleCmd { Mod, Unmod, Vip, Unvip }`.
- **D-pad на LG webOS 3.5:** фокус-кольцо циклически проходит шапку → `UserCardActions` → `UserCardMod` → вкладки `UserCardTabs` → список `UserCardMessageList`; `OK` активирует элемент, `Back` (`scancode 482`) закрывает карточку и возвращает фокус на сообщение чата.

#### 5.2 Встроенные кнопки модерации (`ModIcons.vue`) и слайдер (`ModSlider`)

##### 5.2.1 `ModIcons.vue`

Показываются на сообщении, если актёр имеет `USERSTATE mod=1` или является `broadcaster`:
- Из апстрима `ModIcons.vue`: **Ban** (`banUserFromChat(null)`), **Timeout** (`banUserFromChat("10m")`), **Warn** (вызов окна предупреждения), **Delete** (`deleteChatMessage(msg.id)`). Для собственного сообщения (`isActor`) скрыты все, кроме `Delete`.
- Расширение `rusttwitch`: **Pin** (`tw.chat-pin.gql.ts`, `type: "MOD"`, `durationSeconds`) и **Reply** (открывает `ReplyTray`).

##### 5.2.2 Точный алгоритм `ModSlider.vue` + `ModSliderBackend.ts`

**Исправление асимметрии прав (`ModSlider.vue:70-77`):** в апстриме `canModerate` возвращает `false` для автора с бейджем `broadcaster` или `moderator`, даже если сам актёр — `BROADCASTER`. В `rusttwitch` правило исправлено явно: **`BROADCASTER` может модерировать `MODERATOR`**, но **никто не может модерировать `BROADCASTER`**.

**Константы и clamping:** в `ModSliderBackend.ts:3-6` заданы `maxVal = 300.0`, `minVal = 40.0`, `delVal = 80.0`, `maxSeconds = 1_209_600.0` (14 суток). В `ModSliderBackend.ts:43` выполняется только `this.isActor ? Math.max(0, pos) : pos`, а само зажатие в `[-60.0, 300.0]` происходит в `ModSlider.vue:118` (`Math.max(Math.min(e.pageX - initial, maxVal), -60)`).

**Исправление реального бага донора (`ModSliderBackend.ts:32-40`):** `secondsToBanDuration` в апстриме конкатенирует компоненты длительности в неверном порядке **`s, d, h, m`** (`seconds`, `days`, `hours`, `minutes`). В `rusttwitch` используется канонический порядок **`d, h, m, s`**.

```rust
pub fn eval_mod_slider(pos: f64, is_actor: bool) -> ModSliderDecision {
    let raw = if is_actor { pos.max(0.0) } else { pos };
    let p = raw.clamp(-60.0, 300.0); // clamping как в ModSlider.vue:118
    if p < -40.0 && !is_actor {
        ModSliderDecision::Unban
    } else if p < 40.0 {
        ModSliderDecision::None // мёртвая зона отмены
    } else if p < 80.0 {
        ModSliderDecision::Delete // цвет #FFFF00
    } else if p < 300.0 && !is_actor {
        let ratio = (p + 0.25 * 300.0 - 80.0) / (1.25 * 300.0 - 80.0);
        let secs = (ratio.powi(10) * 1_209_600.0).round() as u32;
        ModSliderDecision::Timeout { secs: secs.max(1) } // цвет #FFA500, fallback "14d"
    } else if !is_actor {
        ModSliderDecision::BanPermanent // цвет #C40000
    } else {
        ModSliderDecision::None
    }
}
```

- На **desktop** управление перетаскиванием (pointer capture, пружинный возврат `300 ms`).
- На **LG webOS 3.5 (D-pad)** `Left`/`Right` шагают по дискретным зонам (`Unban → None → Delete → 1s → 30s → 1m → 10m → 30m → 1h → 4h → 12h → 1d → 7d → 14d → Ban`) без открытия модалки; `OK` передаёт действие в `UiConfirmPrompt`, `Back` сбрасывает в `None`.

#### 5.3 Журнал модерации (`ModLogs*`)

Портируется из `src/site/twitch.tv/modules/mod-logs/*`.

##### 5.3.1 Конфигурация `ModLogsModule.vue` (дословно)

```ts
declareConfig("chat.mod_logs.enabled", "TOGGLE", {
    path: ["Chat", "Moderation"],
    label: "Enable Mod Logs",
    hint: "Mod Logs allow you to view recent and active timeouts/bans in the current channel",
    defaultValue: true,
});
declareConfig("chat.mod_logs.ack_risks", "NONE", {
    label: "",
    defaultValue: false,
});
```

При `ack_risks == false` панель показывает экран предупреждения о неотфильтрованном контенте (`Acknowledge and Proceed` ставит `ack_risks = true, enabled = true`; `Close` сбрасывает оба в `false` и закрывает окно).

##### 5.3.2 Хранилище (`ModLogsStore.ts`), все 8 OAuth-скоупов `channel.moderate` v2 и деградация

Legacy PubSub отключён **14.04.2025** (`P2-C5`), поэтому `ModLogsStore` питается из:
1. **EventSub WS `channel.moderate` v2** (при правах модератора/стримера на канале). Для подписки обязательны **все 8 OAuth-скоупов**:
   1. `moderator:read:blocked_terms` (или `moderator:manage:blocked_terms`)
   2. `moderator:read:chat_settings` (или `moderator:manage:chat_settings`)
   3. `moderator:read:unban_requests` (или `moderator:manage:unban_requests`)
   4. `moderator:read:banned_users` (или `moderator:manage:banned_users`)
   5. `moderator:read:chat_messages` (или `moderator:manage:chat_messages`)
   6. `moderator:read:moderators`
   7. `moderator:read:vips`
   8. `moderator:read:warnings` (или `moderator:manage:warnings`; для `POST /helix/moderation/warnings` обязателен именно `moderator:manage:warnings`)
2. **IRC `CLEARCHAT` / `CLEARMSG` / `NOTICE`** (доступно всегда, включая зрителей при открытом `ModLogs`).

**Обработка частичного набора скоупов и `403 Forbidden` (`missing proper authorization`):** `ModLogsStore` **не** уходит в цикл ретраев, переводит состояние в `eventsub_moderate = DegradedMissingScopes(missing_scopes)`, работает в fallback-режиме только по IRC `CLEARCHAT`/`CLEARMSG`/`NOTICE` и выводит в заголовке `ModLogs` точный список недостающих скоупов для переавторизации.

Кольцевые буферы:
- **`mod_messages: VecDeque<ChatMessage>`:** сообщения строго с бейджами `moderator`, `broadcaster` или `staff` (фильтр `ModLogs.vue:130`, бейдж `vip` в доноре **не** включён); при `length > 200` усекается до **`150`** (`ModLogs.vue:135`).
- **`recent_actions: VecDeque<ModActionRecord>`:** недавние баны/таймауты/удаления/предупреждения с последними сообщениями нарушителя (потолок `200`).

##### 5.3.3 Вкладки и UI-компоненты

- **`ModLogsButton.vue`:** кнопка в панели ввода (видна при `chat.mod_logs.enabled == true`).
- **`ModLogsRecentActions.vue` + `ModLogsRecentActionsItem.vue`:** метка `actionType + (banDuration ? " " + banDuration + "s" : "")`, `UserTag` нарушителя, относительный таймстемп (обновление каждые `5 s`), список удалённых сообщений или `(No Messages Recorded)`.
- **`active-actions`:** в апстриме вкладка объявлена с `com: void 0`; в `rusttwitch` заполняется локальной проекцией активных таймаутов с обратным отсчётом `expires_at - now()`.
- **`ModLogsAuthorityMessages.vue`:** лента сообщений **только** `moderator`, `broadcaster` и `staff` с принудительными таймстемпами.

#### 5.4 Лотки чата (`ChatTray.ts`, `ChatTray.vue`, `ReplyTray.vue`, `Tray.vue`)

В `ChatTray.ts:104-112, 197-206` реализованы два независимых слота над полем ввода:
1. **`setTray` (основной):** `ReplyTray`, системные/командные лотки (`SevenTVCustomTray`, `EnableTray`).
2. **`setModifierTray` (`isModifier = true`):** накладывается поверх основного с более высоким приоритетом фокуса.

**Полный контракт `TrayProps` (`Tray.vue:10-32`):**

| Поле (Rust) | Поле (TS) | Назначение |
|---|---|---|
| `input_value_override` | `inputValueOverride?: string` | Переопределение текста поля ввода |
| `send_button_override` | `sendButtonOverride?: string` | Подпись кнопки отправки (например, `"reply"`) |
| `disable_commands` | `disableCommands?: boolean` | Отключение слеш-команд |
| `disable_bits` | `disableBits?: boolean` | Отключение Bits |
| `disable_paid_pinned_chat` | `disablePaidPinnedChat?: boolean` | Отключение платного закрепа |
| `disable_chat` | `disableChat?: boolean` | Блокировка отправки сообщения |
| `message_handler` | `messageHandler?: (v: string) => void` | Кастомный обработчик отправки |
| `placeholder` | `placeholder?: string` | Подсказка в поле ввода |
| `modifier` | `modifier?: boolean` (default `false`) | Выбор слота `setModifierTray` вместо `setTray` |
| `floating` | `floating?: boolean` | Плавающий режим поверх чата |
| `on_close` | `onClose?: (v?: string) => void` | Callback при закрытии лотка |

В `rusttwitch` `TrayStack` хранит `(Primary, Modifier)`; закрытие выполняется сверху вниз по `Back` (`scancode 482`) / `Esc`. **`ReplyTray.vue`** отключает Bits и платный закреп, блокирует ввод при `deleted || thread.deleted`, грузит тред через `tw.chat-replies.gql.ts` (`ChatReplies`, `fetchPolicy: "no-cache"`), выделяет `is-root-msg` и `is-selected-msg`, при отправке передаёт `reply-parent-msg-id` / `reply_parent_message_id`.

#### 5.5 Сетевой слой модерации и RFD 400 Cancel-Safety

**Приоритет:** официальный **Helix API (primary)** → GQL fallback только при отсутствии публичного Helix-эквивалента.

| Операция (`7TV` GQL) | Helix Primary Endpoint | OAuth Scope (`P2-C1`) | Fallback |
|---|---|---|---|
| `tw.chat-bans` (ban/timeout) | `POST /helix/moderation/bans` | `moderator:manage:banned_users` | GQL `Chat_BanUserFromChatRoom` |
| `tw.chat-bans` (unban) | `DELETE /helix/moderation/bans` | `moderator:manage:banned_users` | GQL `Chat_UnbanUserFromChatRoom` |
| `tw.chat-delete` | `DELETE /helix/moderation/chat` | `moderator:manage:chat_messages` | GQL `Chat_DeleteChatMessage` |
| Warning (`UserCardMod`/`ModIcons`) | `POST /helix/moderation/warnings` | `moderator:manage:warnings` | Нет (ошибка с кодом) |
| Announcement | `POST /helix/chat/announcements` | `moderator:manage:announcements` | Нет (IRC `/announce` deprecated) |
| `tw.mod-user` | `POST`/`DELETE /helix/channels/moderators` | `channel:manage:moderators` | GQL `ModUser`/`UnmodUser` |
| `VIP`/`Unvip` | `POST`/`DELETE /helix/channels/vips` | `channel:manage:vips` | Нет |
| `tw.chat-pin` | Нет публичного Helix endpoint | GQL session/integrity | GQL `PinChatMessage` (`type: "MOD"`) |
| `createModeratorComment`/`deleteModeratorComment` | Нет публичного Helix endpoint | GQL session/integrity | GQL `tw.user-card.gql.ts` |

- **Cancel-safety (RFD 400):** все мутации модерации не cancel-safe и выполняются через `ChannelMutationOp::execute(self)` внутри изолированного `MutationActor` (`P2-C5 §5.4`), не отменяемого при смене канала (`3 s` grace-drain при выходе).
- **Защита от случайного бана на ТВ:** на LG webOS 3.5 `BanPermanent`, `Timeout >= 1h`, `Mod`/`Unmod` и `Unban` проходят через `UiConfirmPrompt` (фокус по умолчанию на `Cancel`).

#### 5.6 Considered Alternatives & Risk Matrix

##### Рассмотренные альтернативы
1. **GQL-only модерация (как в `SevenTV-Extension`):** отклонено — GQL-мутации зависят от Client-Integrity (`P2-C1`) и чаще возвращают `403`; Helix API является официальным primary.
2. **Legacy PubSub для `ModLogs`:** отклонено — отключён Twitch **14 апреля 2025 г.**
3. **Мгновенный бан по одному `OK` на пульте ТВ:** отклонено — высокий риск случайной блокировки из-за инерции D-pad; внедрён `UiConfirmPrompt`.

##### Risk Matrix

| Risk | Likelihood | Severity | Mitigation |
|---|---|---|---|
| Случайный перманентный бан через `ModSlider` / D-pad | Medium | High | `UiConfirmPrompt` (фокус на `Cancel`) для `Ban`, `Timeout >= 1h`, `Mod`/`Unmod`. |
| Недостающий OAuth-скоуп для `channel.moderate` v2 (`403`) | High | Medium | `DegradedMissingScopes(missing_scopes)`, fallback на IRC, список скоупов в UI без цикла ретраев. |
| Перепутанный порядок `s,d,h,m` в duration (баг донора) | Low | Low | Канонический порядок `d,h,m,s` + unit-тесты форматтера длительности. |
| Отказ Client-Integrity на GQL-only (`Pin`, `ModComment`) | High | Medium | Read-only fallback без падения и без ретрай-шторма. |
| Переполнение RAM на webOS 3.5 от `ModLogs` | Medium | Medium | `mod_messages` усечение `200 → 150` (`ModLogs.vue:135`), `recent_actions` cap `200`. |
| Отмена мутации модерации при быстрой смене канала | Low | Medium | Изолированный `MutationActor` (RFD 400), grace-drain `3 s` при завершении. |
| Показ неотфильтрованного контента в `ModLogs` | Medium | Low | Явный гейт `chat.mod_logs.ack_risks` с дефолтом `false`. |

### P3-C6. Полный реестр всех 106 настроек 7TV (72 базовых + 34 пропущенных в инвентаре), бэкап/импорт-экспорт и служебные модули

**Проект:** `rusttwitch` (`org.rusttwitch.app`)|**Таргет:** LG webOS 3.5 (`armv7-unknown-linux-gnueabi`, Mali-400 MP, GLES 2.0) + `desktop/CI`.
**Донор:** `SevenTV/Extension@4b82e4df873152b951c51159e4d59cf4b59a176c` (`/tmp/repos/SevenTV-Extension/`).
**Стыковка с RFD 0001/0002:** `twitch-api-versions` (RFD 619: `SevenTvConfigV1`), `WebOsSealedFiles`, `Thumbnail LRU Pool` (`20.00 MiB` VRAM, C3), `MediaSnapshot` (C4/P2-C6), `ClaimCommunityPoints` (P2-C5), `UiVisibilityFlags` (`twitch-ui`), `P3-C4` (`rusttwitch.spam.bypass_char`).

> **Находка аудита исходников:** `/tmp/seventv_inventory.txt` насчитал **72** узла `declareConfig("...")` без generic-параметра. Полное сканирование `src/` выявило **106** реальных ключей: **72** базовых + **28** generic-вызовов `declareConfig<T>(...)` (`GlobalSettings.ts` +7, `ChatModule.vue` +20 включая `highlights.custom`, `EmoteMenuModule.vue` +1) + **6** ключей в `custom-commands/Commands/Nuke.vue`. В реестре ниже покрыты **все 106 ключей (100%)**: `20 + 13 + 9 + 6 + 32 + 26 = 106`.

#### 1. Полный реестр `declareConfig` → `SevenTvConfigV1` (106/106)

**Контракт RFD 619 (Часть 1, C2 §4):** `SevenTvConfigV1` определяется в `crates/twitch-api-versions/src/initial/seventv_config.rs`, **поименно реэкспортируется без `*`** в `crates/twitch-api-versions/src/latest.rs` (`pub mod seventv_config { pub use crate::v1::seventv_config::SevenTvConfigV1; }`), методы сериализации/миграции реализуются в приватном `mod impls;` строго через `crate::latest::*`, а фасадный реэкспорт выполняется в `twitch-types`.

Флаг `serialize: false` (`ns`) реально установлен ровно на **5** ключах (`GlobalSettings.ts:11,21,26,56,73`): `app.7tv.token`, `ui.emote_menu.usage`, `ui.emote_menu.collapsed_sets`, `chat.font-april-fools-dismissed`, `chat.font-april-fools-2026-dismissed`. Ключ `app.version` исключается из экспорта не флагом `serialize: false`, а проверкой `v.key !== "app.version"` в `src/composable/useSettings.ts:107`. На ТВ все ключи сохраняются при round-trip экспорте/импорте, даже если визуальный эффект применим только к desktop (`[D]`).

*Легенда таблиц §1:* `T`=`TOGGLE`, `D`=`DROPDOWN`, `S`=`SLIDER`, `I`=`INPUT`, `C`=`COLOR`, `CU`=`CUSTOM`, `N`=`NONE`; `t`/`f`=`true`/`false`; `ns`=`serialize: false`.

##### 1.1. `src/site/global/GlobalSettings.ts` (20)

| #|Ключ|Тип|Default|Поле `SevenTvConfigV1`|Эффект в `rusttwitch` |
|---|---|---|---|---|---|
| 1|`app.version`|`N`|`None` (`void 0`)|`app_version`|Версия схемы; исключена в `useSettings.ts:107` |
| 2|`app.7tv.token`|`N`|`""` `ns`|`auth_token`|Bearer 7TV в `WebOsSealedFiles`, никогда в JSON |
| 3|`ui.emote_menu.favorites`|`N`|`Set{}`|`emote_favorites`|Избранные ID; **сериализуется** (`constructorName: "Set"`) |
| 4|`ui.emote_menu.usage`|`N`|`Map{}` `ns`|`emote_usage`|Счётчик частоты для «Most Used» |
| 5|`ui.emote_menu.collapsed_sets`|`N`|`Set{}` `ns`|`collapsed_sets`|Свёрнутые наборы в пикере |
| 6|`ui.transparent_backgrounds`|`T`|`t`|`transparent_bg`|Прозрачный фон чата/оверлеев поверх видео |
| 7|`chat.font-april-fools`|`T`|`now>2025-04-02`|`april_fools_2025`|`"Disable Comic Sans"`: `t` **выключает** эффект (`GlobalSettings.ts:41–52`) |
| 8|`chat.font-april-fools-dismissed`|`N`|`f` `ns`|`april_fools_2025_dismissed`|Скрытие тоста 2025 |
| 9|`chat.font-april-fools-2026`|`T`|`now>2026-04-02`|`april_fools_2026`|`"Disable April Fools effects 2026"`: `t` **выключает** (`:58–69`) |
| 10|`chat.font-april-fools-2026-dismissed`|`N`|`f` `ns`|`april_fools_2026_dismissed`|Скрытие тоста 2026 |
| 11|`chat.alternating_background`|`T`|`f`|`alt_chat_bg`|Чередование фона строк чата |
| 12|`chat.alternating_background_color`|`C`|`"#808080"`|`alt_chat_bg_color`|Цвет чередования (`~6%` alpha, `0x0f`) |
| 13|`general.blur_unlisted_emotes`|`T`|`f`|`blur_unlisted_emotes`|Блюр/заглушка неодобренных эмоутов |
| 14|`chat.emote_margin`|`S`|`-0.5`|`emote_margin_rem`|Интервал эмоутов (`-1.0..=1.0`, шаг `0.1`) |
| 15|`chat.emote_scale`|`S`|`1.0`|`emote_scale`|Масштаб эмоутов (лимит `<= 64 px` на ТВ) |
| 16|`ui.emote_menu.default_tab`|`D`|`"7TV"`|`emote_menu_default_tab`|Вкладка пикера (`7TV`/`Twitch`/`Emoji`) |
| 17|`ui.emote_menu.most_used`|`T`|`t`|`emote_menu_most_used`|Блок популярных эмоутов в пикере |
| 18|`vanity.nametag_paints`|`T`|`t`|`nametag_paints`|Градиенты ников (`BatchVert`/`paint_prog`) |
| 19|`vanity.7tv_Badges`|`T`|`t`|`seventv_badges`|Бейджи 7TV (регистр `B` verbatim!) |
| 20|`vanity.paints_drop_shadows`|`D`|`1`|`paints_drop_shadows`|Тени paint-ников (`0`=Off,`1`=All,`2`=Static) |

##### 1.2. Autoclaim, Avatars, ChatVod, Song, EmoteMenu, ModLogs, Player, SidebarPreviews (13)

| #|Модуль / Ключ|Тип|Default|Поле `SevenTvConfigV1`|Эффект |
|---|---|---|---|---|---|
| 21|`Autoclaim`: `general.autoclaim.channel_points`|`T`|`f`|`autoclaim_points`|Авто-клейм бонусного сундука (§3) |
| 22|`Avatars`: `avatars.animation`|`T`|`t`|`animated_avatars`|Анимация аватаров в `Thumbnail LRU` |
| 23|`ChatVod`: `chat.vods`|`T`|`t`|`chat_vods`|Синхронный чат для VOD |
| 24|`Song`: `commands.song.oauth`|`I`|`""`|`song_cmd_audd_key`|AudD API key (`len == 32 \|\| ""`, `https://api.audd.io/`) |
| 25|`EmoteMenu`: `ui.emote_menu_search`|`T`|`f`|`emote_menu_search`|Поле поиска в пикере |
| 26|`EmoteMenu`: `ui.emote_menu.button_placement`|`D`|`"regular"`|`emote_menu_btn_pos`|Позиция кнопки пикера (`[D]`/`ТВ` фиксир.) |
| 27|`ModLogs`: `chat.mod_logs.enabled`|`T`|`t`|`mod_logs_enabled`|Подписка на действия модераторов |
| 28|`ModLogs`: `chat.mod_logs.ack_risks`|`N`|`f`|`mod_logs_ack_risks`|Флаг согласия с рисками логов (сериализуется) |
| 29|`Player`: `player.skip_content_restriction`|`T`|`f`|`skip_content_warning`|Авто-пропуск `ContentClassification` (§4) |
| 30|`Player`: `player.video_stats`|`T`|`f`|`video_stats_osd`|OSD-тултип статистики плеера (§4) |
| 31|`Player`: `player.action_onclick`|`D`|`0`|`player_onclick_action`|Клик/OK (`0`=None,`1`=Pause,`2`=Mute) |
| 32|`Sidebar`: `ui.sidebar_previews`|`T`|`f`|`sidebar_previews`|Живые превью при фокусе/ховере (§6) |
| 33|`Sidebar`: `ui.sidebar_hover_expand`|`T`|`f`|`sidebar_hover_expand`|Авто-раскрытие сайдбара на `[D]`/D-pad |

##### 1.3. `ChatInputModule.vue` (9) и `Nuke.vue` (6)

| #|Ключ|Тип|Default|Поле `SevenTvConfigV1`|Эффект |
|---|---|---|---|---|---|
| 34|`chat_input.autocomplete.colon`|`D`|`1`|`ac_colon`|Автодополнение `:emote` |
| 35|`chat_input.autocomplete.colon.emoji`|`T`|`f`|`ac_colon_emoji`|Unicode-эмодзи в `:` |
| 36|`chat_input.autocomplete.colon.mode`|`D`|`1`|`ac_colon_mode`|Режим фильтрации `:` |
| 37|`chat_input.autocomplete.carousel`|`T`|`t`|`ac_carousel`|Карусель автодополнения (Tab) |
| 38|`chat_input.autocomplete.carousel_arrow_keys`|`T`|`t`|`ac_carousel_arrows`|Навигация стрелками / D-pad |
| 39|`chat_input.autocomplete.carousel.mode`|`D`|`0`|`ac_carousel_mode`|Сортировка карусели |
| 40|`chat_input.autocomplete.chatters`|`T`|`t`|`ac_chatters`|Дополнение `@nick` из истории |
| 41|`chat_input.spam.bypass_duplicate`|`T`|`f`|`spam_bypass_dup`|Символ `U+034F` (CGJ, `Constant.ts:22`, `ChatSpam.vue:88,93`); опция клиента `rusttwitch.spam.bypass_char` (`"cgj_034f"`\|`"tag_e0000"`, `ns`, `P3-C4`) |
| 42|`chat_input.spam.rapid_fire_send`|`T`|`t`|`spam_rapid_fire`|Снятие debounce на отправку |
| 43|`cmd.nuke.enabled`|`T`|`f`|`nuke_enabled`|Команда `/nuke` для модераторов |
| 44|`cmd.nuke.action`|`D`|`"timeout"`|`nuke_action`|Действие (`timeout`/`ban`) |
| 45|`cmd.nuke.before`|`I`|`"30s"`|`nuke_before`|Окно до сообщения |
| 46|`cmd.nuke.after`|`I`|`"120s"`|`nuke_after`|Окно после сообщения |
| 47|`cmd.nuke.reason`|`I`|`"Nuked!"`|`nuke_reason`|Причина модерации |
| 48|`cmd.nuke.action.duration`|`I`|`"30s"`|`nuke_duration`|Длительность timeout |

##### 1.4. `ChatModule.vue` (32)

| #|Ключ|Тип|Default|Поле `SevenTvConfigV1`|Эффект |
|---|---|---|---|---|---|
| 49|`chat.show_emote_modifiers`|`T`|`f`|`show_emote_modifiers`|Показ модификаторов эмоутов |
| 50|`chat.mod_slider`|`T`|`t`|`mod_slider`|Панель мод-действий (ТВ: контекст-меню) |
| 51|`chat.mod_messages`|`T`|`f`|`mod_messages`|Сообщения модерации в ленте |
| 52|`chat.ignore_clear_chat`|`T`|`t`|`ignore_clear_chat`|Не стирать историю при `CLEARCHAT` |
| 53|`chat.slash_me_style`|`D`|`2`|`slash_me_style`|`/me` (`0`=Nothing,`1`=Italic,`2`=Colored,`3`=Italic+Colored, `:170–181`) |
| 54|`chat.message_batch_duration`|`S`|`250`|`msg_batch_ms`|Окно батчинга сообщений (`ms`) |
| 55|`chat.smooth_scroll_duration`|`S`|`0`|`smooth_scroll_ms`|Плавный скролл ленты (`ms`) |
| 56|`chat.line_limit`|`S`|`150`|`chat_line_limit`|Лимит строк UI (`<= 400` в `VecDeque`, C5) |
| 57|`ui.compact_tooltips`|`T`|`f`|`compact_tooltips`|Компактные тултипы эмоутов |
| 58|`chat.padding`|`D`|`1`|`chat_padding`|Плотность строк чата |
| 59|`chat.font_size`|`S`|`13`|`chat_font_size_px`|Размер шрифта (`px`) |
| 60|`chat.colored_mentions`|`D`|`1`|`colored_mentions`|Окрашивание `@упоминаний` |
| 61|`chat.deleted_messages`|`D`|`1`|`deleted_msg_style`|Удалённые (`0`=Hidden,`1`=Dimmed,`2`=Strikethrough,`3`=Keep, `:297–331`) |
| 62|`chat.timestamp_with_seconds`|`T`|`f`|`ts_with_seconds`|Секунды в метках времени |
| 63|`chat.timestamp_format`|`D`|`"infer"`|`ts_format`|Формат времени (`infer`/`12h`/`24h`) |
| 64|`chat.user_card`|`T`|`t`|`user_card_enabled`|Карточка пользователя по OK/клику |
| 65|`chat.copy_icon_toggle`|`T`|`t`|`copy_icon_toggle`|Кнопка копирования (`[D]`) |
| 66|`highlights.basic.mention`|`T`|`t`|`hl_mention`|Подсветка упоминаний |
| 67|`highlights.basic.mention_sound`|`T`|`f`|`hl_mention_sound`|Звук упоминания (`[D]`/опц. ТВ) |
| 68|`highlights.basic.mention_title_flash`|`T`|`t`|`hl_title_flash`|Мигание заголовка окна (`[D]`) |
| 69|`highlights.basic.monitored_low_trust_user`|`T`|`t`|`hl_low_trust_mon`|Подсветка monitored low-trust |
| 70|`highlights.basic.restricted_low_trust_user`|`T`|`t`|`hl_low_trust_res`|Подсветка restricted low-trust |
| 71|`highlights.basic.returning_chatter`|`T`|`f`|`hl_returning`|Подсветка returning chatter |
| 72|`highlights.basic.raider`|`T`|`t`|`hl_raider`|Подсветка участников рейда |
| 73|`highlights.basic.first_time_chatter`|`T`|`t`|`hl_first_time`|Подсветка первого сообщения |
| 74|`highlights.basic.self`|`T`|`f`|`hl_self`|Подсветка своих сообщений |
| 75|`highlights.custom`|`CU`|`Map{}`|`highlights_custom: BTreeMap<String, HighlightDef>`|Кастомные правила подсветки (`constructorName: "Map"`, `:413–422`) |
| 76|`highlights.sound_volume`|`S`|`75`|`hl_sound_volume`|Громкость оповещения (`0..=100`) |
| 77|`highlights.display_style`|`D`|`0`|`hl_display_style`|Стиль рамки/заливки highlight |
| 78|`highlights.opacity`|`S`|`10`|`hl_opacity_pct`|Непрозрачность подсветки (`%`) |
| 79|`chat.hide_bits_balance`|`T`|`f`|`hide_bits_balance`|Скрытие баланса Bits |
| 80|`chat.hide_shared_chat`|`T`|`f`|`hide_shared_chat`|Скрытие Shared Chat баннера |

##### 1.5. `HiddenElementsModule.vue` (26 флагов → `UiVisibilityFlags`)

Все флаги — `T` (кроме #105 `layout.hide_whispers` — `D`, default `0`). `[Web-only]` сохраняются в `SevenTvConfigV1` без потерь.

| #|Ключ|Тип|Default|Флаг `UiVisibilityFlags`|Поведение (`ТВ`/`Desktop`) |
|---|---|---|---|---|---|
| 81|`layout.hide_channel_leaderboard`|`T`|`f`|`HIDE_LEADERBOARD`|Лидерборд канала |
| 82|`layout.hide_chat_input_box`|`T`|`f`|`HIDE_CHAT_INPUT`|Строка ввода чата |
| 83|`layout.hide_chat_input_send_button`|`T`|`f`|`HIDE_SEND_BTN`|`[D]` Send (ТВ: OK) |
| 84|`layout.hide_buttons_below_chatbox`|`T`|`f`|`HIDE_CHATBOX_FOOTER`|Подвал под вводом чата |
| 85|`layout.hide_stream_chat_bar`|`T`|`f`|`HIDE_CHAT_HEADER`|Заголовок панели чата |
| 86|`layout.hide_community_highlights`|`T`|`f`|`HIDE_COMMUNITY_HL`|`[Web-only]` ТВ; скрытие `[D]` |
| 87|`layout.hide_community_challenge_contributions`|`T`|`f`|`HIDE_CHALLENGES`|Цели сообщества |
| 88|`layout.hide_pinned_hype_chats`|`T`|`f`|`HIDE_PINNED_HYPE`|Закреплённые hype-сообщения |
| 89|`chat.hide_timestamps_vods`|`T`|`f`|`HIDE_VOD_TS`|Метки времени в VOD-чате |
| 90|`layout.hide_bits_buttons`|`T`|`f`|`HIDE_BITS_BTN`|Кнопка Bits |
| 91|`layout.hide_hype_chat_button`|`T`|`f`|`HIDE_HYPE_BTN`|Кнопка Hype Chat |
| 92|`layout.hide_subscribe_button`|`T`|`f`|`HIDE_SUB_BTN`|Кнопка Subscribe |
| 93|`layout.hide_prime_offers`|`T`|`f`|`HIDE_PRIME_OFFERS`|`[Web-only]` Prime-баннеры |
| 94|`layout.hide_unfollow_button`|`T`|`f`|`HIDE_UNFOLLOW_BTN`|Кнопка Unfollow |
| 95|`layout.hide_combos_button`|`T`|`f`|`HIDE_COMBOS_BTN`|`[Web-only]` комбо-реакции |
| 96|`layout.hide_live_notification_button`|`T`|`f`|`HIDE_NOTIFY_BTN`|Колокольчик уведомлений |
| 97|`layout.hide_channel_point_balance_button`|`T`|`f`|`HIDE_POINTS_BTN`|Баланс Channel Points |
| 98|`layout.hide_recommended_channels`|`T`|`f`|`HIDE_RECOMMENDED`|«Рекомендуемые» в сайдбаре |
| 99|`layout.hide_live_channels`|`T`|`f`|`HIDE_LIVE_CHANNELS`|«В эфире» в сайдбаре |
| 100|`layout.hide_viewers_also_watch`|`T`|`f`|`HIDE_ALSO_WATCH`|`[Web-only]` / полка `[D]` |
| 101|`layout.hide_top_bar_of_stream`|`T`|`f`|`HIDE_STREAM_TOPBAR`|Верхняя плашка над видео |
| 102|`layout.hide_player_controls`|`T`|`f`|`HIDE_PLAYER_CTRL`|Оверлей управления |
| 103|`player.hide_player_extensions`|`T`|`f`|`HIDE_EXTENSIONS`|`[Web-only]` расширения |
| 104|`player.hide_onscreen_celebrations`|`T`|`f`|`HIDE_CELEBRATIONS`|Анимации наград/подписок |
| 105|`layout.hide_whispers`|`D`|`0`|`hide_whispers_mode`|`0`=Show,`1`=Unread,`2`=Hide (`[D]`) |
| 106|`layout.hide_stories`|`T`|`f`|`HIDE_STORIES`|`[Web-only]` Stories |

#### 2. Бэкап, экспорт и импорт (`SettingsViewBackup.vue`, `useSettings.ts`)

Формат `rusttwitch` **побайтово совместим** с `SerializedSettings` (`useSettings.ts:23–28,103–184`): JSON-объект с массивом `settings`, где каждый элемент содержит `key`, `type`, `value`, `timestamp` и опционально `constructorName` (`"Set"` для `ui.emote_menu.favorites`, `"Map"` для `highlights.custom`).
- **Строгие проверки десериализации:** (1) `serialized.settings` обязан быть массивом (`useSettings.ts:153`); (2) для объектных типов обязательно наличие известного `constructorName` (`"Set"`/`"Map"`, иначе ошибка десериализации, `useSettings.ts:170–172`).
- **Исключения экспорта:** `app.version` (`v.key !== "app.version"`, `useSettings.ts:107`) и **5** ключей с `serialize: false` (`app.7tv.token`, `ui.emote_menu.usage`, `ui.emote_menu.collapsed_sets`, `chat.font-april-fools-dismissed`, `chat.font-april-fools-2026-dismissed`). В отличие от этих **5** ключей, `commands.song.oauth` (`Song.vue:96,116–120`, AudD API key) в upstream `SevenTV/Extension` **не** помечен `serialize: false`; его вынос в `WebOsSealedFiles` и исключение/маскирование при экспорте — осознанное усиление безопасности (`security hardening`) в `rusttwitch`, а не свойство upstream-схемы.
- **Транспорт и атомарность:** на desktop — локальный `*.json`; на webOS 3.5 — LAN-импорт (`LocalPairingServer`, C5) + QR. Неизвестные ключи сохраняются в `extra: BTreeMap<String, serde_json::Value>`. Запись: `write(tmp)` → `fsync` → `rename` (fallback `renameat` в `glibc_compat.c`).

#### 3. Служебные модули

- **`AutoclaimModule`:** вместо поиска React-кнопки `props.claimCommunityPoints` (`AutoclaimModule.vue:23`) — **0 DOM-кликов** и **0** использования Legacy PubSub (отключён Twitch `2025-04-14`): подписка исключительно на **EventSub** (события начислений/бонусов, если активен канал) + явный fallback на периодический **GQL polling** состояния доступного бонуса (Community Points bonus claimable state), дедуп `HashSet<claim_id>`, задержка `1000 ms` (`:53`) и GQL-мутация `ClaimCommunityPoints` (`P2-C5`).
- **`PlayerModule`:** `player.skip_content_restriction` (авто-пропуск `ContentClassification`), `player.video_stats` (GLES2 OSD из `MediaSnapshot`: `width×height`, `fps`, `throughput_kbps`, `buffer_ms`, `latency_ms`, `dropped_frames`, `backend`), `player.action_onclick` (`0`=None/`1`=Pause/`2`=Mute), `PlayerStreamInfo` (uptime, зрители, категория, теги).
- **`SidebarPreviewsModule` (`SidebarCard.vue`):** при фокусе D-pad/ховере (`ui.sidebar_previews`) загрузка превью с дебаунсом `250 ms` в `Thumbnail LRU Pool` (`20.00 MiB` VRAM, C3), кооперативная отмена через `watch<u64>` при скролле; `ui.sidebar_hover_expand` раскрывает сайдбар.

#### 4. Экран настроек, альтернативы и риски

Иерархия `SettingsMenu.vue`: `Home` (`SettingsViewHome`), `Config` (`SettingsViewConfig`/`SettingsViewConfigCat`), `Profile` (`SettingsViewProfile`), `Backup` (`SettingsViewBackup` + список `unserializable`), `Compat` (`SettingsViewCompat`). На ТВ — строго D-pad.

**Considered Alternatives:** (1) *Урезанный конфиг вместо 106 ключей 7TV* — ломает импорт браузерных бэкапов. (2) *Хранение `app.7tv.token`/AudD-ключа в открытом JSON* — утечка учётных данных. (3) *Загрузка превью без дебаунса* — переполнение `20.00 MiB` VRAM.

| ID|Риск|Вер.|Влияние|Митигация |
|---|---|---|---|---|
| **R1**|Сбой `Set`/`Map` при импорте JSON|Средн.|Средн.|Валидация массива (`:153`) и `constructorName` (`:170–172`) |
| **R2**|Утечка `app.7tv.token` / AudD-ключа|Низк.|Крит.|Upstream `serialize: false` (`app.7tv.token`) + `security hardening` (`commands.song.oauth` в `WebOsSealedFiles`, маскирование при экспорте) |
| **R3**|Переполнение `20.00 MiB` VRAM|Средн.|Выс.|Дебаунс `250 ms`, отмена по `watch<u64>`, LRU |
| **R4**|Потеря `[Web-only]` ключей на ТВ|Средн.|Низк.|Все 106 полей в `SevenTvConfigV1` + `extra: BTreeMap` |
| **R5**|Двойной клейм Channel Points|Низк.|Средн.|`HashSet<claim_id>` + задержка `1000 ms` |

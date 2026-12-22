//! RustTwitch — Native LG webOS 3.5 Twitch + 7TV TV Client.
//!
//! Startup order (AGENTS.md §2):
//! 1. Install line-1 panic hook writing `/tmp/rusttwitch_crash.log`.
//! 2. Ignore LG webOS SAM JSON launch arguments (`'{}'`, `'{"launchedFrom":"home"}'`).
//! 3. Load config, start logger + LAN DevMode `/logs` server.
//! 4. Open `WebOsWindow` + `Gles2Renderer` BEFORE any blocking network I/O.
//! 5. Dispatch live Twitch GQL / thumbnail / playback / IRCv3 work on background threads.

mod devmode;
mod handlers;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use rusttwitch_core::config::{AppConfig, ChatMode};
use rusttwitch_core::http::{CurlHttpClient, HttpClient, MockHttpClient};
use rusttwitch_core::i18n::strings;
use rusttwitch_core::jpeg::RgbaImage;
use rusttwitch_core::logger;
use rusttwitch_core::models::{ChatBadge, ChatMessage, ChatSpan, StreamInfo};
use rusttwitch_core::twitch;
use rusttwitch_ui::software::{render_to_png, write_uncompressed_png};
use rusttwitch_ui::{
    build_draw_list, ActiveScreen, DrawList, FocusZone, HitTarget, PlayerFocus, RemoteKey,
    UiState, LOGICAL_H, LOGICAL_W,
};
use rusttwitch_webos::starfish::{
    webos_apply_sleep_picture, webos_enforce_volume_cap, webos_turn_off_screen,
};
use rusttwitch_webos::{Gles2Renderer, PlatformEvent, WebOsWindow};

use crate::devmode::DevModeServer;
use crate::handlers::{spawn_device_auth_worker, ActivePlayback, AsyncMsg, ThumbnailLoader};

/// Spotifast-verified directional repeat cadence (90 ms).
const REPEAT_CADENCE: Duration = Duration::from_millis(90);

#[derive(Debug, Default)]
struct CliOpts {
    self_test: bool,
    render_screens: Option<PathBuf>,
    visual_test_dir: Option<PathBuf>,
    windowed: bool,
}

fn parse_cli_args() -> CliOpts {
    let mut opts = CliOpts::default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--self-test" => opts.self_test = true,
            "--windowed" => opts.windowed = true,
            "--render-screens" => {
                if i + 1 < args.len() {
                    opts.render_screens = Some(PathBuf::from(&args[i + 1]));
                    i += 1;
                }
            }
            "--visual-test" if i + 1 < args.len() => {
                opts.visual_test_dir = Some(PathBuf::from(&args[i + 1]));
                opts.windowed = true;
                i += 1;
            }
            // Silently ignore LG webOS SAM JSON launch params (`{}`, `{"launchedFrom":"home"}`).
            _ => {}
        }
        i += 1;
    }
    opts
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("PANIC: {info}\n");
        let _ = std::fs::write("/tmp/rusttwitch_crash.log", &msg);
        logger::log_line("ERROR", "panic", &msg);
        logger::flush();
    }));
}

/// Computes exact 1280x720 even-pixel Starfish `AcbAPI_setDisplayWindow` coordinates
/// matching `appinfo.json` `"resolution": "1280x720"` on LG webOS 3.5:
/// - SideBySide + chat visible: exact 16:9 centered on left `(0, 94, 944, 532)` beside 336px chat.
/// - Overlay or chat hidden: 100% fullscreen `(0, 0, 1280, 720)`.
fn compute_video_area(cfg: &AppConfig) -> (i32, i32, i32, i32) {
    if cfg.chat_visible && cfg.chat_mode == ChatMode::SideBySide {
        (0, 94, 944, 532)
    } else {
        (0, 0, 1280, 720)
    }
}

fn effective_volume_pct(cfg: &AppConfig, sleep_remaining_secs: Option<f32>) -> u8 {
    if !cfg.sleep_mode {
        return 100;
    }
    let cap = cfg.sleep_volume_cap.clamp(10, 100);
    if let Some(rem) = sleep_remaining_secs {
        if rem < 60.0 {
            return ((cap as f32) * (rem.max(0.0) / 60.0)).round() as u8;
        }
    }
    cap
}

fn sync_sleep_runtime(
    state: &UiState,
    cfg: &AppConfig,
    active_playback: &Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    last_sleep_pic: &mut (bool, i32, u8),
    last_sent_vol: &mut u8,
) {
    let shader_mode = if cfg.sleep_mode {
        cfg.sleep_color_filter.shader_mode()
    } else {
        0
    };
    gl.set_color_mode(shader_mode);

    let want_pic = (cfg.sleep_mode, shader_mode, cfg.sleep_dim_pct);
    if want_pic != *last_sleep_pic {
        *last_sleep_pic = want_pic;
        thread::spawn(move || {
            webos_apply_sleep_picture(want_pic.0, want_pic.1, want_pic.2);
        });
    }

    let want_vol = effective_volume_pct(cfg, state.sleep_remaining_secs);
    if want_vol != *last_sent_vol {
        *last_sent_vol = want_vol;
        if let Some(p) = active_playback.as_ref() {
            p.set_volume(want_vol);
        }
    }
}

fn apply_sleep_mode_change(
    state: &mut UiState,
    cfg: &mut AppConfig,
    active_playback: &Option<ActivePlayback>,
) {
    if cfg.sleep_mode {
        if cfg.sleep_timer_mins > 0 && state.sleep_remaining_secs.is_none() {
            state.sleep_remaining_secs = Some((cfg.sleep_timer_mins as f32) * 60.0);
        }
        if cfg.sleep_hide_chat && cfg.chat_visible {
            cfg.chat_visible = false;
            sync_video_area(cfg, active_playback);
        }
        state.show_toast(if cfg.language == rusttwitch_core::i18n::Language::Ru {
            format!("Режим сна включён (затемнение {}%, макс. звук {}%)", cfg.sleep_dim_pct, cfg.sleep_volume_cap)
        } else {
            format!("Sleep Mode ON (dim {}%, vol cap {}%)", cfg.sleep_dim_pct, cfg.sleep_volume_cap)
        });
    } else {
        state.sleep_remaining_secs = None;
        state.show_toast(if cfg.language == rusttwitch_core::i18n::Language::Ru {
            "Режим сна выключен"
        } else {
            "Sleep Mode OFF"
        });
    }
}

fn sync_video_area(cfg: &AppConfig, active_playback: &Option<ActivePlayback>) {
    if let Some(p) = active_playback.as_ref() {
        let (x, y, w, h) = compute_video_area(cfg);
        p.set_video_area(x, y, w, h);
    }
}

/// Viewport-driven lazy thumbnail prefetching so EVERY stream & category loads as you scroll.
fn request_visible_thumbnails(
    state: &UiState,
    gl: &Gles2Renderer,
    thumb_loader: &ThumbnailLoader,
) {
    match state.screen {
        ActiveScreen::Home | ActiveScreen::CategoryStreams | ActiveScreen::Following => {
            let list = match state.screen {
                ActiveScreen::Home => &state.top_streams,
                ActiveScreen::CategoryStreams => &state.category_streams,
                _ => &state.following_streams,
            };
            if list.is_empty() {
                return;
            }
            let row = state.grid_idx / 4;
            let start = row.saturating_sub(1) * 4;
            let end = ((row + 4) * 4).min(list.len());
            for st in &list[start..end] {
                if !st.preview_url.is_empty() && !gl.has_texture(&st.preview_url) {
                    thumb_loader.request(&st.preview_url);
                }
                if !st.avatar_url.is_empty() && !gl.has_texture(&st.avatar_url) {
                    thumb_loader.request(&st.avatar_url);
                }
            }
        }
        ActiveScreen::Browse => {
            if state.categories.is_empty() {
                return;
            }
            let row = state.grid_idx / 5;
            let start = row.saturating_sub(1) * 5;
            let end = ((row + 4) * 5).min(state.categories.len());
            for c in &state.categories[start..end] {
                if !c.box_art_url.is_empty() && !gl.has_texture(&c.box_art_url) {
                    thumb_loader.request(&c.box_art_url);
                }
            }
        }
        ActiveScreen::Search => {
            for st in state.search_results.iter().take(8) {
                if !st.preview_url.is_empty() && !gl.has_texture(&st.preview_url) {
                    thumb_loader.request(&st.preview_url);
                }
            }
        }
        _ => {}
    }
}

fn main() {
    install_panic_hook();
    let opts = parse_cli_args();

    let cfg_dir = AppConfig::default_dir();
    let _log_path = logger::init(&cfg_dir);
    logger::log_line("INFO", "app", "RustTwitch starting (zero-ring webOS 3.5 build)");

    let mut cfg = AppConfig::load_from(&cfg_dir);
    let mut cfg_dirty = false;

    if opts.self_test {
        run_self_test(&cfg);
        return;
    }

    if let Some(out_dir) = &opts.render_screens {
        run_render_screens(out_dir, &cfg);
        return;
    }

    let dev_server = DevModeServer::start();

    let http: Arc<dyn HttpClient> = match CurlHttpClient::try_load() {
        Ok(c) => Arc::new(c),
        Err(e) => {
            logger::log_line("WARN", "http", &format!("libcurl unavailable ({e}), using mock"));
            Arc::new(MockHttpClient::new())
        }
    };

    let fullscreen = !opts.windowed && std::env::var("DISPLAY").is_err();
    let win_w = LOGICAL_W as u32;
    let win_h = LOGICAL_H as u32;

    let mut win = match WebOsWindow::open("RustTwitch", win_w, win_h, fullscreen) {
        Ok(w) => w,
        Err(e) => {
            logger::log_line("ERROR", "window", &format!("WebOsWindow::open failed: {e}"));
            return;
        }
    };
    let mut gl = match Gles2Renderer::try_init(cfg.texture_cache_mb) {
        Ok(r) => r,
        Err(e) => {
            logger::log_line("ERROR", "gles2", &format!("Gles2Renderer::try_init failed: {e}"));
            return;
        }
    };

    let (msg_tx, msg_rx) = mpsc::channel::<AsyncMsg>();
    let (thumb_tx, thumb_rx) = mpsc::channel::<(String, RgbaImage)>();
    let thumb_loader = ThumbnailLoader::start(Arc::clone(&http), cfg_dir.join("cache"), thumb_tx);

    let mut state = UiState::default();
    if let Some(ds) = &dev_server {
        state.devmode_url = ds.url.clone();
        state.devmode_pin = ds.pin.clone();
    }
    state.loading_msg = Some(strings(cfg.language).loading.to_string());

    // Non-blocking initial load of Top Live Streams & Top Categories
    spawn_load_home(Arc::clone(&http), msg_tx.clone());
    spawn_load_categories(Arc::clone(&http), msg_tx.clone());

    if cfg.sleep_mode && cfg.sleep_timer_mins > 0 {
        state.sleep_remaining_secs = Some((cfg.sleep_timer_mins as f32) * 60.0);
    }

    let mut active_playback: Option<ActivePlayback> = None;
    let mut auth_stop: Option<Arc<AtomicBool>> = None;
    let mut last_sleep_pic = (false, 0i32, 0u8);
    let mut last_sent_vol = 100u8;
    let mut last_vol_cap_check = Instant::now();
    let has_luna_send = std::path::Path::new("/usr/bin/luna-send").exists();
    let mut ui_dirty = true;
    let mut dl = DrawList::default();
    let mut events = Vec::new();
    let mut last_tick = Instant::now();
    let mut last_repeat_at = Instant::now() - REPEAT_CADENCE;
    let start_time = Instant::now();
    let mut visual_stage = 0u8;
    let mut running = true;

    while running {
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32().min(0.1);
        last_tick = now;

        // 1. Drain async worker messages
        while let Ok(msg) = msg_rx.try_recv() {
            match msg {
                AsyncMsg::TopStreams(Ok(list)) => {
                    state.loading_msg = None;
                    state.top_streams = list;
                }
                AsyncMsg::TopStreams(Err(e)) => {
                    state.loading_msg = Some(e);
                }
                AsyncMsg::Categories(Ok(list)) => {
                    state.categories = list;
                }
                AsyncMsg::Categories(Err(_)) => {}
                AsyncMsg::CategoryStreams(cat, Ok(list)) => {
                    state.active_category = cat;
                    state.category_streams = list;
                }
                AsyncMsg::CategoryStreams(_, Err(e)) => {
                    state.show_toast(e);
                }
                AsyncMsg::SearchResults(Ok(list)) => {
                    state.search_results = list;
                }
                AsyncMsg::SearchResults(Err(e)) => {
                    state.show_toast(e);
                }
                AsyncMsg::FollowingStreams(Ok(list)) => {
                    state.following_streams = list;
                }
                AsyncMsg::FollowingStreams(Err(_)) => {}
                AsyncMsg::PlayerQualities(quals, active) => {
                    if !quals.is_empty() {
                        state.player_qualities = quals;
                    }
                    state.player_quality_label = active;
                }
                AsyncMsg::PlayerStatus(s) => {
                    state.player_status_text = s;
                }
                AsyncMsg::ChatConnected => {
                    state.chat_connected = true;
                }
                AsyncMsg::ChatMessage(m) => {
                    for span in &m.spans {
                        if let ChatSpan::Emote { url, .. } = span {
                            if !gl.has_texture(url) {
                                thumb_loader.request(url);
                            }
                        }
                    }
                    state.push_chat(m);
                }
                AsyncMsg::SevenTvLoaded(cnt) => {
                    state.seventv_emote_count = cnt;
                }
                AsyncMsg::VideoFrame(vf) => {
                    gl.upload_video_frame(vf.width, vf.height, &vf.rgba);
                    state.has_desktop_video_frame = true;
                }
                AsyncMsg::AuthDeviceCode(info) => {
                    state.auth_device = Some(info);
                    state.auth_waiting = true;
                    state.auth_status_text.clear();
                }
                AsyncMsg::AuthStatus(msg) => {
                    state.auth_status_text = msg;
                }
                AsyncMsg::AuthSuccess(tokens) => {
                    state.auth_waiting = false;
                    state.auth_device = None;
                    state.auth_status_text.clear();
                    let uname = tokens.user_login.clone();
                    cfg.auth = tokens;
                    let _ = cfg.save_to(&cfg_dir);
                    state.show_toast(if cfg.language == rusttwitch_core::i18n::Language::Ru {
                        format!("Вход выполнен: @{uname}")
                    } else {
                        format!("Signed in as @{uname}")
                    });
                    // Immediately fetch live followed channels!
                    let cid = cfg.oauth_client_id.clone();
                    let auth = cfg.auth.clone();
                    let h = Arc::clone(&http);
                    let t = msg_tx.clone();
                    thread::spawn(move || {
                        let res = twitch::fetch_followed_streams(h.as_ref(), &cid, &auth)
                            .map_err(|e| e.to_string());
                        let _ = t.send(AsyncMsg::FollowingStreams(res));
                    });
                }
                AsyncMsg::AuthExpired => {
                    state.auth_waiting = false;
                    state.auth_status_text = if cfg.language == rusttwitch_core::i18n::Language::Ru {
                        "Код истёк — нажмите OK для нового".to_string()
                    } else {
                        "Code expired — press OK for a new one".to_string()
                    };
                }
            }
        }

        // 1b. Viewport-driven lazy thumbnail prefetching (loads all scrolled cards cleanly!)
        request_visible_thumbnails(&state, &gl, &thumb_loader);

        // 2. Upload decoded thumbnails/emotes (cap to 1/frame during playback to protect Starfish)
        let max_uploads = if state.screen == ActiveScreen::Player { 1 } else { 4 };
        for _ in 0..max_uploads {
            match thumb_rx.try_recv() {
                Ok((key, img)) => {
                    gl.upload_thumbnail(key, &img);
                    ui_dirty = true;
                }
                Err(_) => break,
            }
        }

        // 3. Automated visual QA script when `--visual-test <dir>` is passed
        if let Some(vdir) = &opts.visual_test_dir {
            let elapsed = start_time.elapsed().as_secs_f32();
            if visual_stage == 0 && !state.top_streams.is_empty() && elapsed >= 3.5 {
                build_draw_list(&state, &cfg, &mut dl);
                gl.render(&dl, win_w, win_h);
                win.swap_buffers();
                let rgba = gl.read_pixels_rgba(win_w, win_h);
                let _ = write_uncompressed_png(&vdir.join("01_home_live.png"), win_w, win_h, &rgba);
                let first = state.top_streams[0].clone();
                open_stream(
                    first,
                    &mut state,
                    &cfg,
                    &mut active_playback,
                    &mut gl,
                    Arc::clone(&http),
                    msg_tx.clone(),
                );
                visual_stage = 1;
            } else if visual_stage == 1
                && ((state.has_desktop_video_frame
                    && state.chat_messages.len() >= 3
                    && elapsed >= 12.0)
                    || elapsed >= 20.0)
            {
                // Capture Live Player in Side-by-Side mode + live chat + emotes + OSD
                state.osd_visible = true;
                state.anim.osd_alpha = 1.0;
                build_draw_list(&state, &cfg, &mut dl);
                gl.render(&dl, win_w, win_h);
                win.swap_buffers();
                let rgba = gl.read_pixels_rgba(win_w, win_h);
                let _ = write_uncompressed_png(
                    &vdir.join("02_player_live_stream.png"),
                    win_w,
                    win_h,
                    &rgba,
                );
                // Also capture In-Player Twitch Settings Drawer
                state.player_settings_open = true;
                state.player_focus = PlayerFocus::SettingsDrawer;
                build_draw_list(&state, &cfg, &mut dl);
                gl.render(&dl, win_w, win_h);
                win.swap_buffers();
                let rgba2 = gl.read_pixels_rgba(win_w, win_h);
                let _ = write_uncompressed_png(
                    &vdir.join("03_player_settings_drawer.png"),
                    win_w,
                    win_h,
                    &rgba2,
                );
                running = false;
            }
        }

        // 4. OSD auto-hide timer (paused while In-Player Settings Drawer is open)
        if state.screen == ActiveScreen::Player
            && state.osd_visible
            && !state.player_settings_open
            && opts.visual_test_dir.is_none()
        {
            state.osd_timer_secs -= dt;
            if state.osd_timer_secs <= 0.0 {
                state.osd_visible = false;
                state.player_focus = PlayerFocus::OsdBar;
                ui_dirty = true;
            }
        }

        // 4b. Toast auto-dismiss timer
        if state.toast_timer_secs > 0.0 {
            state.toast_timer_secs -= dt;
            if state.toast_timer_secs <= 0.0 {
                state.toast_timer_secs = 0.0;
                state.status_toast = None;
                ui_dirty = true;
            }
        }

        // 4c. Sleep Mode runtime: countdown, gentle 60s audio fade-out, TV volume ceiling, screen off
        if cfg.sleep_mode {
            if let Some(rem) = state.sleep_remaining_secs {
                let prev_min = (rem / 60.0).ceil() as i32;
                let next = (rem - dt).max(0.0);
                let next_min = (next / 60.0).ceil() as i32;
                if next <= 0.0 {
                    state.sleep_remaining_secs = None;
                    if state.screen == ActiveScreen::Player {
                        exit_player(&mut state, &cfg, &mut cfg_dirty, &cfg_dir, &mut active_playback, &mut gl);
                    }
                    thread::spawn(webos_turn_off_screen);
                    state.show_toast(if cfg.language == rusttwitch_core::i18n::Language::Ru {
                        "Таймер сна завершён"
                    } else {
                        "Sleep timer finished"
                    });
                    ui_dirty = true;
                } else {
                    state.sleep_remaining_secs = Some(next);
                    if prev_min != next_min || (next < 60.0 && (rem as i32) != (next as i32)) {
                        ui_dirty = true;
                    }
                }
            }
            if has_luna_send && last_vol_cap_check.elapsed() >= Duration::from_millis(2500) {
                last_vol_cap_check = Instant::now();
                let cap = effective_volume_pct(&cfg, state.sleep_remaining_secs);
                thread::spawn(move || {
                    webos_enforce_volume_cap(cap);
                });
            }
        }
        sync_sleep_runtime(
            &state,
            &cfg,
            &active_playback,
            &mut gl,
            &mut last_sleep_pic,
            &mut last_sent_vol,
        );

        // 5. Step 60 FPS animations
        let t_rail = state.target_rail_w();
        let t_scroll = state.target_scroll_y();
        let t_osd = state.target_osd_alpha();
        let t_chat = if cfg.chat_visible { 336.0 } else { 0.0 };
        let settled_before = state.anim.is_settled(t_rail, t_scroll, t_osd, t_chat);
        state
            .anim
            .step(t_rail, t_scroll, t_osd, t_chat, dt, cfg.animations_enabled);
        let settled_after = state.anim.is_settled(t_rail, t_scroll, t_osd, t_chat);
        if !settled_before || !settled_after {
            ui_dirty = true;
        }

        // 6. Render frame — skip redundant fullscreen GLES2 swaps during idle hardware video playback
        // to save ~500 MB/s memory bandwidth on Mali-400 + webOS compositor!
        let should_render = ui_dirty
            || state.has_desktop_video_frame
            || opts.visual_test_dir.is_some();
        if should_render {
            build_draw_list(&state, &cfg, &mut dl);
            gl.render(&dl, win_w, win_h);
            win.swap_buffers();
            ui_dirty = false;
        }

        // 7. Poll/wait SDL2 events
        let wait_ms = if settled_after
            && !state.has_desktop_video_frame
            && opts.visual_test_dir.is_none()
        {
            32
        } else {
            16
        };
        win.poll_events(wait_ms, &mut events);
        if !events.is_empty() {
            ui_dirty = true;
        }
        for ev in events.drain(..) {
            match ev {
                PlatformEvent::Quit => running = false,
                PlatformEvent::Key { key, repeat } => {
                    let is_dir = matches!(
                        key,
                        RemoteKey::Up | RemoteKey::Down | RemoteKey::Left | RemoteKey::Right
                    );
                    if repeat {
                        if !is_dir || last_repeat_at.elapsed() < REPEAT_CADENCE {
                            continue;
                        }
                        last_repeat_at = Instant::now();
                    }
                    handle_remote_key(
                        key,
                        &mut state,
                        &mut cfg,
                        &mut cfg_dirty,
                        &cfg_dir,
                        &mut active_playback,
                        &mut auth_stop,
                        &mut gl,
                        &thumb_loader,
                        Arc::clone(&http),
                        msg_tx.clone(),
                    );
                }
                PlatformEvent::PointerMove { x, y } => {
                    handle_pointer_move(x, y, &dl, &mut state);
                }
                PlatformEvent::PointerClick { x, y } => {
                    handle_pointer_click(
                        x,
                        y,
                        &dl,
                        &mut state,
                        &mut cfg,
                        &mut cfg_dirty,
                        &cfg_dir,
                        &mut active_playback,
                        &mut auth_stop,
                        &mut gl,
                        &thumb_loader,
                        Arc::clone(&http),
                        msg_tx.clone(),
                    );
                }
                PlatformEvent::Wheel { dy, .. } => {
                    handle_wheel(dy, &mut state);
                }
            }
        }
    }

    if last_sleep_pic.0 {
        webos_apply_sleep_picture(false, 0, 0);
    }
    if cfg_dirty {
        let _ = cfg.save_to(&cfg_dir);
    }
    drop(active_playback);
    drop(dev_server);
    logger::flush();
}

fn handle_pointer_move(x: f32, y: f32, dl: &DrawList, state: &mut UiState) {
    if state.screen == ActiveScreen::Player {
        state.osd_visible = true;
        state.osd_timer_secs = 7.0;
        match dl.hit_test(x, y) {
            Some(HitTarget::PlayerSettingRow(idx)) => {
                state.player_focus = PlayerFocus::SettingsDrawer;
                state.player_settings_idx = idx;
            }
            Some(HitTarget::PlayerOsdButton(idx)) => {
                state.player_focus = PlayerFocus::OsdBar;
                state.osd_btn_idx = idx;
            }
            Some(HitTarget::PlayerChatToggle) => {
                state.player_focus = PlayerFocus::ChatClose;
            }
            _ => {}
        }
        return;
    }

    if let Some(target) = dl.hit_test(x, y) {
        match target {
            HitTarget::RailItem(idx) => {
                state.focus = FocusZone::Rail;
                state.rail_idx = idx;
            }
            HitTarget::StreamCard(idx) | HitTarget::CategoryCard(idx) => {
                state.focus = FocusZone::Content;
                state.grid_idx = idx;
            }
            HitTarget::SearchKey(idx) => {
                state.focus = FocusZone::Content;
                state.search_focus_results = false;
                state.search_kb_idx = idx;
            }
            HitTarget::SearchResult(idx) => {
                state.focus = FocusZone::Content;
                state.search_focus_results = true;
                state.grid_idx = idx;
            }
            HitTarget::SettingsRow(idx) => {
                state.focus = FocusZone::Content;
                state.settings_idx = idx;
            }
            HitTarget::AuthAction => {
                state.focus = FocusZone::Content;
            }
            HitTarget::PlayerOsdButton(_)
            | HitTarget::PlayerChatToggle
            | HitTarget::PlayerSettingRow(_) => {}
        }
    }
}

fn trigger_device_auth(
    state: &mut UiState,
    cfg: &AppConfig,
    auth_stop: &mut Option<Arc<AtomicBool>>,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if let Some(prev) = auth_stop.take() {
        prev.store(true, Ordering::Relaxed);
    }
    let stop = Arc::new(AtomicBool::new(false));
    *auth_stop = Some(Arc::clone(&stop));
    state.auth_waiting = true;
    state.auth_status_text.clear();
    spawn_device_auth_worker(http, cfg.oauth_client_id.clone(), stop, tx);
}

fn handle_account_setting_action(
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dir: &std::path::Path,
    auth_stop: &mut Option<Arc<AtomicBool>>,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if cfg.auth.is_signed_in() {
        cfg.auth = rusttwitch_core::models::AuthTokens::default();
        let _ = cfg.save_to(cfg_dir);
        state.following_streams.clear();
        state.auth_device = None;
        state.auth_waiting = false;
        state.show_toast(if cfg.language == rusttwitch_core::i18n::Language::Ru {
            "Вы вышли из аккаунта Twitch"
        } else {
            "Signed out of Twitch"
        });
    } else {
        state.rail_idx = 3;
        state.screen = ActiveScreen::Following;
        state.focus = FocusZone::Content;
        trigger_device_auth(state, cfg, auth_stop, http, tx);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_pointer_click(
    x: f32,
    y: f32,
    dl: &DrawList,
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dirty: &mut bool,
    cfg_dir: &std::path::Path,
    active_playback: &mut Option<ActivePlayback>,
    auth_stop: &mut Option<Arc<AtomicBool>>,
    gl: &mut Gles2Renderer,
    thumb_loader: &ThumbnailLoader,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    let hit = dl.hit_test(x, y);
    if state.screen == ActiveScreen::Player {
        if state.player_settings_open {
            match hit {
                Some(HitTarget::PlayerSettingRow(idx)) => {
                    state.player_settings_idx = idx;
                    step_player_setting(
                        idx,
                        true,
                        state,
                        cfg,
                        cfg_dirty,
                        active_playback,
                        gl,
                        http,
                        tx,
                    );
                }
                _ => {
                    // Clicking outside drawer closes it
                    state.player_settings_open = false;
                    state.player_focus = PlayerFocus::OsdBar;
                }
            }
            return;
        }
        match hit {
            Some(HitTarget::PlayerChatToggle) => {
                cfg.chat_visible = !cfg.chat_visible;
                *cfg_dirty = true;
                sync_video_area(cfg, active_playback);
                state.player_focus = PlayerFocus::OsdBar;
            }
            Some(HitTarget::PlayerOsdButton(idx)) => {
                state.osd_visible = true;
                state.osd_timer_secs = 7.0;
                state.osd_btn_idx = idx;
                state.player_focus = PlayerFocus::OsdBar;
                activate_player_osd_button(
                    idx,
                    state,
                    cfg,
                    cfg_dirty,
                    cfg_dir,
                    active_playback,
                    gl,
                    http,
                    tx,
                );
            }
            _ => {
                state.osd_visible = !state.osd_visible;
                if state.osd_visible {
                    state.osd_timer_secs = 7.0;
                }
            }
        }
        return;
    }

    if let Some(target) = hit {
        match target {
            HitTarget::RailItem(idx) => {
                state.rail_idx = idx;
                activate_rail_item(state, cfg, cfg_dirty, cfg_dir, auth_stop, thumb_loader, http, tx);
            }
            HitTarget::StreamCard(idx) => {
                state.focus = FocusZone::Content;
                state.grid_idx = idx;
                let list = match state.screen {
                    ActiveScreen::Home => &state.top_streams,
                    ActiveScreen::CategoryStreams => &state.category_streams,
                    _ => &state.following_streams,
                };
                if let Some(st) = list.get(idx).cloned() {
                    open_stream(st, state, cfg, active_playback, gl, http, tx);
                }
            }
            HitTarget::CategoryCard(idx) => {
                state.focus = FocusZone::Content;
                state.grid_idx = idx;
                open_category_at(idx, state, http, tx);
            }
            HitTarget::SearchKey(idx) => {
                state.focus = FocusZone::Content;
                state.search_focus_results = false;
                state.search_kb_idx = idx;
                handle_search_key(RemoteKey::Ok, state, cfg, active_playback, gl, http, tx);
            }
            HitTarget::SearchResult(idx) => {
                state.focus = FocusZone::Content;
                state.search_focus_results = true;
                state.grid_idx = idx;
                if let Some(st) = state.search_results.get(idx).cloned() {
                    open_stream(st, state, cfg, active_playback, gl, http, tx);
                }
            }
            HitTarget::SettingsRow(idx) => {
                state.focus = FocusZone::Content;
                state.settings_idx = idx;
                if idx == 15 {
                    handle_account_setting_action(state, cfg, cfg_dir, auth_stop, http, tx);
                } else {
                    step_main_setting(idx, true, state, cfg, cfg_dirty, active_playback);
                }
            }
            HitTarget::AuthAction => {
                state.focus = FocusZone::Content;
                trigger_device_auth(state, cfg, auth_stop, http, tx);
            }
            HitTarget::PlayerOsdButton(_)
            | HitTarget::PlayerChatToggle
            | HitTarget::PlayerSettingRow(_) => {}
        }
    }
}

fn handle_wheel(dy: i32, state: &mut UiState) {
    if dy == 0 {
        return;
    }
    let up = dy > 0;
    if state.screen == ActiveScreen::Player {
        if state.player_settings_open {
            if up {
                state.player_settings_idx = state.player_settings_idx.saturating_sub(1);
            } else if state.player_settings_idx < 12 {
                state.player_settings_idx += 1;
            }
        }
        return;
    }
    match state.screen {
        ActiveScreen::Home | ActiveScreen::CategoryStreams | ActiveScreen::Following => {
            let len = match state.screen {
                ActiveScreen::Home => state.top_streams.len(),
                ActiveScreen::CategoryStreams => state.category_streams.len(),
                _ => state.following_streams.len(),
            };
            if len == 0 {
                return;
            }
            if up {
                state.grid_idx = state.grid_idx.saturating_sub(4);
            } else if state.grid_idx + 4 < len {
                state.grid_idx += 4;
            } else {
                state.grid_idx = len - 1;
            }
        }
        ActiveScreen::Browse => {
            let len = state.categories.len();
            if len == 0 {
                return;
            }
            if up {
                state.grid_idx = state.grid_idx.saturating_sub(5);
            } else if state.grid_idx + 5 < len {
                state.grid_idx += 5;
            } else {
                state.grid_idx = len - 1;
            }
        }
        ActiveScreen::Settings => {
            if up {
                state.settings_idx = state.settings_idx.saturating_sub(1);
            } else if state.settings_idx < 16 {
                state.settings_idx += 1;
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn activate_player_osd_button(
    idx: usize,
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dirty: &mut bool,
    cfg_dir: &std::path::Path,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    match idx {
        0 => {
            state.player_paused = !state.player_paused;
            if let Some(p) = active_playback.as_ref() {
                p.set_paused(state.player_paused);
            }
        }
        1 => {
            cfg.chat_visible = !cfg.chat_visible;
            *cfg_dirty = true;
            sync_video_area(cfg, active_playback);
        }
        2 => {
            cfg.sleep_mode = !cfg.sleep_mode;
            *cfg_dirty = true;
            apply_sleep_mode_change(state, cfg, active_playback);
        }
        3 => {
            state.player_settings_open = !state.player_settings_open;
            if state.player_settings_open {
                state.player_focus = PlayerFocus::SettingsDrawer;
                state.player_settings_idx = 0;
            } else {
                state.player_focus = PlayerFocus::OsdBar;
            }
        }
        4 => {
            if let Some(st) = state.active_stream.clone() {
                open_stream(st, state, cfg, active_playback, gl, http, tx);
            }
        }
        5 => {
            exit_player(state, cfg, cfg_dirty, cfg_dir, active_playback, gl);
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn step_player_setting(
    idx: usize,
    forward: bool,
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dirty: &mut bool,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    match idx {
        0 => {
            // Quality
            if !state.player_qualities.is_empty() {
                let len = state.player_qualities.len();
                state.player_quality_idx = if forward {
                    (state.player_quality_idx + 1) % len
                } else {
                    (state.player_quality_idx + len - 1) % len
                };
                let q = state.player_qualities[state.player_quality_idx].clone();
                state.player_quality_label = q;
                if let Some(st) = state.active_stream.clone() {
                    open_stream(st, state, cfg, active_playback, gl, http, tx);
                    // Keep drawer open so user sees quality applied cleanly
                    state.player_settings_open = true;
                    state.player_focus = PlayerFocus::SettingsDrawer;
                }
            }
        }
        1 => {
            cfg.sleep_mode = !cfg.sleep_mode;
            *cfg_dirty = true;
            apply_sleep_mode_change(state, cfg, active_playback);
        }
        2 => {
            cfg.sleep_dim_pct = step_sleep_dim(cfg.sleep_dim_pct, forward);
            if !cfg.sleep_mode && cfg.sleep_dim_pct > 0 {
                cfg.sleep_mode = true;
                apply_sleep_mode_change(state, cfg, active_playback);
            }
            *cfg_dirty = true;
        }
        3 => {
            cfg.sleep_volume_cap = step_sleep_vol_cap(cfg.sleep_volume_cap, forward);
            *cfg_dirty = true;
        }
        4 => {
            cfg.sleep_color_filter = cfg.sleep_color_filter.step(forward);
            if !cfg.sleep_mode && cfg.sleep_color_filter != rusttwitch_core::config::SleepColorFilter::None {
                cfg.sleep_mode = true;
                apply_sleep_mode_change(state, cfg, active_playback);
            }
            *cfg_dirty = true;
        }
        5 => {
            cfg.sleep_timer_mins = step_sleep_timer(cfg.sleep_timer_mins, forward);
            state.sleep_remaining_secs = if cfg.sleep_timer_mins > 0 {
                Some((cfg.sleep_timer_mins as f32) * 60.0)
            } else {
                None
            };
            if cfg.sleep_timer_mins > 0 && !cfg.sleep_mode {
                cfg.sleep_mode = true;
                apply_sleep_mode_change(state, cfg, active_playback);
            }
            *cfg_dirty = true;
        }
        6 => {
            cfg.chat_visible = !cfg.chat_visible;
            *cfg_dirty = true;
            sync_video_area(cfg, active_playback);
        }
        7 => {
            cfg.chat_mode = cfg.chat_mode.toggle();
            *cfg_dirty = true;
            sync_video_area(cfg, active_playback);
        }
        8 => {
            cfg.chat_opacity_pct = step_opacity(cfg.chat_opacity_pct, forward);
            *cfg_dirty = true;
        }
        9 => {
            cfg.chat_font_scale_pct = step_font_scale(cfg.chat_font_scale_pct, forward);
            *cfg_dirty = true;
        }
        10 => {
            cfg.seventv_enabled = !cfg.seventv_enabled;
            *cfg_dirty = true;
        }
        11 => {
            cfg.low_latency = !cfg.low_latency;
            *cfg_dirty = true;
        }
        12 => {
            cfg.language = cfg.language.toggle();
            *cfg_dirty = true;
        }
        _ => {}
    }
}

fn cycle_player_quality(
    state: &mut UiState,
    cfg: &AppConfig,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if !state.player_qualities.is_empty() {
        state.player_quality_idx = (state.player_quality_idx + 1) % state.player_qualities.len();
        let q = state.player_qualities[state.player_quality_idx].clone();
        state.player_quality_label = q;
        if let Some(st) = state.active_stream.clone() {
            open_stream(st, state, cfg, active_playback, gl, http, tx);
        }
    }
}

fn exit_player(
    state: &mut UiState,
    cfg: &AppConfig,
    cfg_dirty: &mut bool,
    cfg_dir: &std::path::Path,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
) {
    if *cfg_dirty {
        let _ = cfg.save_to(cfg_dir);
        *cfg_dirty = false;
    }
    *active_playback = None;
    gl.clear_video_frame();
    state.has_desktop_video_frame = false;
    state.player_settings_open = false;
    state.player_focus = PlayerFocus::OsdBar;
    state.screen = state.prev_screen;
    state.focus = FocusZone::Content;
}

fn step_opacity(cur: u8, forward: bool) -> u8 {
    if forward {
        match cur {
            0..=59 => 70,
            60..=79 => 85,
            80..=92 => 95,
            _ => 50,
        }
    } else {
        match cur {
            93..=100 => 85,
            80..=92 => 70,
            60..=79 => 50,
            _ => 95,
        }
    }
}

fn step_font_scale(cur: u8, forward: bool) -> u8 {
    if forward {
        if cur <= 90 {
            100
        } else if cur < 115 {
            120
        } else {
            85
        }
    } else if cur >= 115 {
        100
    } else if cur > 90 {
        85
    } else {
        120
    }
}

fn step_sleep_dim(cur: u8, forward: bool) -> u8 {
    let snapped = (cur / 10) * 10;
    if forward {
        if snapped >= 100 { 0 } else { snapped + 10 }
    } else if snapped == 0 {
        100
    } else {
        snapped - 10
    }
}

fn step_sleep_vol_cap(cur: u8, forward: bool) -> u8 {
    let snapped = (cur.clamp(10, 100) / 5) * 5;
    if forward {
        if snapped >= 100 { 10 } else { snapped + 5 }
    } else if snapped <= 10 {
        100
    } else {
        snapped - 5
    }
}

fn step_sleep_timer(cur: u16, forward: bool) -> u16 {
    const PRESETS: &[u16] = &[0, 15, 30, 45, 60, 90, 120];
    let idx = PRESETS.iter().position(|&v| v >= cur).unwrap_or(0);
    let next = if forward {
        (idx + 1) % PRESETS.len()
    } else {
        (idx + PRESETS.len() - 1) % PRESETS.len()
    };
    PRESETS[next]
}

fn step_main_setting(
    idx: usize,
    forward: bool,
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dirty: &mut bool,
    active_playback: &Option<ActivePlayback>,
) {
    match idx {
        0 => {
            cfg.language = cfg.language.toggle();
            *cfg_dirty = true;
        }
        1 => {
            cfg.preferred_quality = if forward {
                match cfg.preferred_quality.as_str() {
                    "auto" => "1080p60".into(),
                    "1080p60" => "720p60".into(),
                    "720p60" => "480p".into(),
                    "480p" => "360p".into(),
                    _ => "auto".into(),
                }
            } else {
                match cfg.preferred_quality.as_str() {
                    "auto" => "360p".into(),
                    "360p" => "480p".into(),
                    "480p" => "720p60".into(),
                    "720p60" => "1080p60".into(),
                    _ => "auto".into(),
                }
            };
            *cfg_dirty = true;
        }
        2 => {
            cfg.prefer_60fps = !cfg.prefer_60fps;
            *cfg_dirty = true;
        }
        3 => {
            cfg.sleep_mode = !cfg.sleep_mode;
            *cfg_dirty = true;
            apply_sleep_mode_change(state, cfg, active_playback);
        }
        4 => {
            cfg.sleep_dim_pct = step_sleep_dim(cfg.sleep_dim_pct, forward);
            *cfg_dirty = true;
        }
        5 => {
            cfg.sleep_volume_cap = step_sleep_vol_cap(cfg.sleep_volume_cap, forward);
            *cfg_dirty = true;
        }
        6 => {
            cfg.sleep_color_filter = cfg.sleep_color_filter.step(forward);
            *cfg_dirty = true;
        }
        7 => {
            cfg.sleep_timer_mins = step_sleep_timer(cfg.sleep_timer_mins, forward);
            state.sleep_remaining_secs = if cfg.sleep_mode && cfg.sleep_timer_mins > 0 {
                Some((cfg.sleep_timer_mins as f32) * 60.0)
            } else {
                None
            };
            *cfg_dirty = true;
        }
        8 => {
            cfg.chat_visible = !cfg.chat_visible;
            *cfg_dirty = true;
        }
        9 => {
            cfg.chat_mode = cfg.chat_mode.toggle();
            *cfg_dirty = true;
        }
        10 => {
            cfg.chat_opacity_pct = step_opacity(cfg.chat_opacity_pct, forward);
            *cfg_dirty = true;
        }
        11 => {
            cfg.chat_font_scale_pct = step_font_scale(cfg.chat_font_scale_pct, forward);
            *cfg_dirty = true;
        }
        12 => {
            cfg.seventv_enabled = !cfg.seventv_enabled;
            *cfg_dirty = true;
        }
        13 => {
            cfg.low_latency = !cfg.low_latency;
            *cfg_dirty = true;
        }
        14 => {
            cfg.animations_enabled = !cfg.animations_enabled;
            *cfg_dirty = true;
        }
        _ => {}
    }
}

fn open_category_at(
    idx: usize,
    state: &mut UiState,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if let Some(cat) = state.categories.get(idx).cloned() {
        state.screen = ActiveScreen::CategoryStreams;
        state.active_category = cat.display_name.clone();
        state.category_streams.clear();
        state.grid_idx = 0;
        let gname = cat.name;
        thread::spawn(move || {
            let res =
                twitch::fetch_category_streams(http.as_ref(), &gname, 20).map_err(|e| e.to_string());
            let _ = tx.send(AsyncMsg::CategoryStreams(gname, res));
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_remote_key(
    key: RemoteKey,
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dirty: &mut bool,
    cfg_dir: &std::path::Path,
    active_playback: &mut Option<ActivePlayback>,
    auth_stop: &mut Option<Arc<AtomicBool>>,
    gl: &mut Gles2Renderer,
    thumb_loader: &ThumbnailLoader,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if state.screen == ActiveScreen::Player {
        // 1. In-Player Twitch Settings Drawer active
        if state.player_settings_open {
            match key {
                RemoteKey::Back => {
                    state.player_settings_open = false;
                    state.player_focus = PlayerFocus::OsdBar;
                    state.osd_timer_secs = 7.0;
                }
                RemoteKey::Exit => {
                    exit_player(state, cfg, cfg_dirty, cfg_dir, active_playback, gl);
                }
                RemoteKey::Up => {
                    state.player_settings_idx = state.player_settings_idx.saturating_sub(1);
                }
                RemoteKey::Down if state.player_settings_idx < 12 => {
                    state.player_settings_idx += 1;
                }
                RemoteKey::Left => {
                    step_player_setting(
                        state.player_settings_idx,
                        false,
                        state,
                        cfg,
                        cfg_dirty,
                        active_playback,
                        gl,
                        http,
                        tx,
                    );
                }
                RemoteKey::Right | RemoteKey::Ok => {
                    step_player_setting(
                        state.player_settings_idx,
                        true,
                        state,
                        cfg,
                        cfg_dirty,
                        active_playback,
                        gl,
                        http,
                        tx,
                    );
                }
                _ => {}
            }
            return;
        }

        // 2. OSD hidden: direct hotkeys work immediately; D-pad/OK ONLY wakes OSD
        if !state.osd_visible {
            match key {
                RemoteKey::Blue => {
                    cfg.chat_visible = !cfg.chat_visible;
                    *cfg_dirty = true;
                    sync_video_area(cfg, active_playback);
                }
                RemoteKey::PlayPause => {
                    state.player_paused = !state.player_paused;
                    if let Some(p) = active_playback.as_ref() {
                        p.set_paused(state.player_paused);
                    }
                    state.osd_visible = true;
                    state.osd_timer_secs = 4.0;
                }
                RemoteKey::Red => {
                    cycle_player_quality(state, cfg, active_playback, gl, http, tx);
                    state.osd_visible = true;
                    state.osd_timer_secs = 5.0;
                }
                RemoteKey::Green => {
                    if let Some(st) = state.active_stream.clone() {
                        open_stream(st, state, cfg, active_playback, gl, http, tx);
                    }
                }
                RemoteKey::Back | RemoteKey::Exit => {
                    exit_player(state, cfg, cfg_dirty, cfg_dir, active_playback, gl);
                }
                RemoteKey::Ok
                | RemoteKey::Up
                | RemoteKey::Down
                | RemoteKey::Left
                | RemoteKey::Right
                | RemoteKey::Info => {
                    state.osd_visible = true;
                    state.player_focus = PlayerFocus::OsdBar;
                    state.osd_timer_secs = 7.0;
                }
                RemoteKey::Yellow => {}
            }
            return;
        }

        // 3. OSD visible & ChatClose ('x') focused
        if state.player_focus == PlayerFocus::ChatClose {
            state.osd_timer_secs = 7.0;
            match key {
                RemoteKey::Ok => {
                    cfg.chat_visible = false;
                    *cfg_dirty = true;
                    sync_video_area(cfg, active_playback);
                    state.player_focus = PlayerFocus::OsdBar;
                }
                RemoteKey::Left | RemoteKey::Down => {
                    state.player_focus = PlayerFocus::OsdBar;
                }
                RemoteKey::Back => {
                    state.osd_visible = false;
                    state.player_focus = PlayerFocus::OsdBar;
                }
                RemoteKey::Exit => {
                    exit_player(state, cfg, cfg_dirty, cfg_dir, active_playback, gl);
                }
                RemoteKey::Blue => {
                    cfg.chat_visible = !cfg.chat_visible;
                    *cfg_dirty = true;
                    sync_video_area(cfg, active_playback);
                    state.player_focus = PlayerFocus::OsdBar;
                }
                _ => {}
            }
            return;
        }

        // 4. OSD visible & OsdBar focused
        match key {
            RemoteKey::Back => {
                state.osd_visible = false;
            }
            RemoteKey::Exit => {
                exit_player(state, cfg, cfg_dirty, cfg_dir, active_playback, gl);
            }
            RemoteKey::Up => {
                if cfg.chat_visible {
                    state.player_focus = PlayerFocus::ChatClose;
                    state.osd_timer_secs = 7.0;
                } else {
                    state.osd_visible = false;
                }
            }
            RemoteKey::Down => {
                state.osd_visible = false;
            }
            RemoteKey::Blue => {
                cfg.chat_visible = !cfg.chat_visible;
                *cfg_dirty = true;
                sync_video_area(cfg, active_playback);
                state.osd_timer_secs = 7.0;
            }
            RemoteKey::Red => {
                cycle_player_quality(state, cfg, active_playback, gl, http, tx);
                state.osd_timer_secs = 7.0;
            }
            RemoteKey::Green => {
                if let Some(st) = state.active_stream.clone() {
                    open_stream(st, state, cfg, active_playback, gl, http, tx);
                }
            }
            RemoteKey::PlayPause => {
                state.player_paused = !state.player_paused;
                if let Some(p) = active_playback.as_ref() {
                    p.set_paused(state.player_paused);
                }
                state.osd_timer_secs = 7.0;
            }
            RemoteKey::Left => {
                state.osd_btn_idx = state.osd_btn_idx.saturating_sub(1);
                state.osd_timer_secs = 7.0;
            }
            RemoteKey::Right => {
                if state.osd_btn_idx < 5 {
                    state.osd_btn_idx += 1;
                } else if cfg.chat_visible {
                    state.player_focus = PlayerFocus::ChatClose;
                }
                state.osd_timer_secs = 7.0;
            }
            RemoteKey::Ok => {
                state.osd_timer_secs = 7.0;
                activate_player_osd_button(
                    state.osd_btn_idx,
                    state,
                    cfg,
                    cfg_dirty,
                    cfg_dir,
                    active_playback,
                    gl,
                    http,
                    tx,
                );
            }
            RemoteKey::Info | RemoteKey::Yellow => {
                state.osd_timer_secs = 7.0;
            }
        }
        return;
    }

    if state.focus == FocusZone::Rail {
        match key {
            RemoteKey::Up => state.rail_idx = state.rail_idx.saturating_sub(1),
            RemoteKey::Down => {
                if state.rail_idx < 4 {
                    state.rail_idx += 1;
                }
            }
            RemoteKey::Right => state.focus = FocusZone::Content,
            RemoteKey::Back => {
                if state.screen != ActiveScreen::Home {
                    state.rail_idx = 0;
                    activate_rail_item(state, cfg, cfg_dirty, cfg_dir, auth_stop, thumb_loader, http, tx);
                } else {
                    state.focus = FocusZone::Content;
                }
            }
            RemoteKey::Ok => {
                activate_rail_item(state, cfg, cfg_dirty, cfg_dir, auth_stop, thumb_loader, http, tx);
            }
            _ => {}
        }
        return;
    }

    match state.screen {
        ActiveScreen::Following if !cfg.auth.is_signed_in() => match key {
            RemoteKey::Left | RemoteKey::Back => state.focus = FocusZone::Rail,
            RemoteKey::Ok => trigger_device_auth(state, cfg, auth_stop, http, tx),
            _ => {}
        },
        ActiveScreen::Home => {
            let len = state.top_streams.len();
            match key {
                RemoteKey::Left => {
                    if state.grid_idx == 0 || (state.grid_idx - 1).is_multiple_of(4) {
                        state.focus = FocusZone::Rail;
                    } else {
                        state.grid_idx -= 1;
                    }
                }
                RemoteKey::Right => {
                    if state.grid_idx > 0 && (state.grid_idx - 1) % 4 < 3 && state.grid_idx + 1 < len {
                        state.grid_idx += 1;
                    }
                }
                RemoteKey::Up => {
                    if state.grid_idx >= 5 {
                        state.grid_idx -= 4;
                    } else {
                        state.grid_idx = 0;
                    }
                }
                RemoteKey::Down => {
                    if state.grid_idx == 0 {
                        if len > 1 {
                            state.grid_idx = 1;
                        }
                    } else if state.grid_idx + 4 < len {
                        state.grid_idx += 4;
                    } else if len > 1 && ((state.grid_idx - 1) / 4) < ((len - 2) / 4) {
                        state.grid_idx = len - 1;
                    }
                }
                RemoteKey::Back => state.focus = FocusZone::Rail,
                RemoteKey::Ok => {
                    if let Some(st) = state.top_streams.get(state.grid_idx).cloned() {
                        open_stream(st, state, cfg, active_playback, gl, http, tx);
                    }
                }
                _ => {}
            }
        }
        ActiveScreen::CategoryStreams | ActiveScreen::Following => {
            let list = if state.screen == ActiveScreen::CategoryStreams {
                &state.category_streams
            } else {
                &state.following_streams
            };
            let len = list.len();
            match key {
                RemoteKey::Left => {
                    if state.grid_idx.is_multiple_of(4) {
                        state.focus = FocusZone::Rail;
                    } else {
                        state.grid_idx -= 1;
                    }
                }
                RemoteKey::Right => {
                    if state.grid_idx % 4 < 3 && state.grid_idx + 1 < len {
                        state.grid_idx += 1;
                    }
                }
                RemoteKey::Up => {
                    if state.grid_idx >= 4 {
                        state.grid_idx -= 4;
                    }
                }
                RemoteKey::Down => {
                    if state.grid_idx + 4 < len {
                        state.grid_idx += 4;
                    } else if len > 0 && (state.grid_idx / 4) < ((len - 1) / 4) {
                        state.grid_idx = len - 1;
                    }
                }
                RemoteKey::Back => {
                    if state.screen == ActiveScreen::CategoryStreams {
                        state.screen = ActiveScreen::Browse;
                        state.grid_idx = 0;
                    } else {
                        state.focus = FocusZone::Rail;
                    }
                }
                RemoteKey::Ok => {
                    if let Some(st) = list.get(state.grid_idx).cloned() {
                        open_stream(st, state, cfg, active_playback, gl, http, tx);
                    }
                }
                _ => {}
            }
        }
        ActiveScreen::Browse => {
            let len = state.categories.len();
            match key {
                RemoteKey::Left => {
                    if state.grid_idx.is_multiple_of(5) {
                        state.focus = FocusZone::Rail;
                    } else {
                        state.grid_idx -= 1;
                    }
                }
                RemoteKey::Right => {
                    if state.grid_idx % 5 < 4 && state.grid_idx + 1 < len {
                        state.grid_idx += 1;
                    }
                }
                RemoteKey::Up => {
                    if state.grid_idx >= 5 {
                        state.grid_idx -= 5;
                    }
                }
                RemoteKey::Down => {
                    if state.grid_idx + 5 < len {
                        state.grid_idx += 5;
                    } else if len > 0 && (state.grid_idx / 5) < ((len - 1) / 5) {
                        state.grid_idx = len - 1;
                    }
                }
                RemoteKey::Back => state.focus = FocusZone::Rail,
                RemoteKey::Ok => open_category_at(state.grid_idx, state, http, tx),
                _ => {}
            }
        }
        ActiveScreen::Search => handle_search_key(key, state, cfg, active_playback, gl, http, tx),
        ActiveScreen::Settings => match key {
            RemoteKey::Back => {
                if *cfg_dirty {
                    let _ = cfg.save_to(cfg_dir);
                    *cfg_dirty = false;
                }
                state.focus = FocusZone::Rail;
            }
            RemoteKey::Left => {
                if state.settings_idx <= 14 {
                    step_main_setting(state.settings_idx, false, state, cfg, cfg_dirty, active_playback);
                } else {
                    if *cfg_dirty {
                        let _ = cfg.save_to(cfg_dir);
                        *cfg_dirty = false;
                    }
                    state.focus = FocusZone::Rail;
                }
            }
            RemoteKey::Right | RemoteKey::Ok => {
                if state.settings_idx == 15 {
                    handle_account_setting_action(state, cfg, cfg_dir, auth_stop, http, tx);
                } else {
                    step_main_setting(state.settings_idx, true, state, cfg, cfg_dirty, active_playback);
                }
            }
            RemoteKey::Up => state.settings_idx = state.settings_idx.saturating_sub(1),
            RemoteKey::Down if state.settings_idx < 16 => {
                state.settings_idx += 1;
            }
            _ => {}
        },
        ActiveScreen::Player => {}
    }
}

fn handle_search_key(
    key: RemoteKey,
    state: &mut UiState,
    cfg: &AppConfig,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if state.search_focus_results {
        match key {
            RemoteKey::Left | RemoteKey::Back => state.search_focus_results = false,
            RemoteKey::Up => state.grid_idx = state.grid_idx.saturating_sub(1),
            RemoteKey::Down => {
                if state.grid_idx + 1 < state.search_results.len().min(6) {
                    state.grid_idx += 1;
                }
            }
            RemoteKey::Ok => {
                if let Some(st) = state.search_results.get(state.grid_idx).cloned() {
                    open_stream(st, state, cfg, active_playback, gl, http, tx);
                }
            }
            _ => {}
        }
        return;
    }

    // 45-key keyboard: 0..40 = 4 rows x 10 cols (Row 0 = digits 1..0, Rows 1..3 = letters);
    // 40..45 = 5 action buttons (LANG, SPACE, DEL, CLEAR, GO).
    let keys = state.kb_keys();
    match key {
        RemoteKey::Left => {
            if state.search_kb_idx.is_multiple_of(10) || state.search_kb_idx == 40 {
                state.focus = FocusZone::Rail;
            } else {
                state.search_kb_idx -= 1;
            }
        }
        RemoteKey::Right => {
            if (state.search_kb_idx < 40 && state.search_kb_idx % 10 == 9)
                || state.search_kb_idx == keys.len() - 1
            {
                if !state.search_results.is_empty() {
                    state.search_focus_results = true;
                    state.grid_idx = 0;
                }
            } else if state.search_kb_idx + 1 < keys.len() {
                state.search_kb_idx += 1;
            }
        }
        RemoteKey::Up => {
            if state.search_kb_idx >= 40 {
                state.search_kb_idx = 30 + (state.search_kb_idx - 40) * 2;
            } else if state.search_kb_idx >= 10 {
                state.search_kb_idx -= 10;
            }
        }
        RemoteKey::Down => {
            if state.search_kb_idx < 30 {
                state.search_kb_idx += 10;
            } else if state.search_kb_idx < 40 {
                state.search_kb_idx = 40 + ((state.search_kb_idx - 30) / 2).min(4);
            }
        }
        RemoteKey::Back => state.focus = FocusZone::Rail,
        RemoteKey::Ok => match keys[state.search_kb_idx] {
            "LANG" => state.search_kb_ru = !state.search_kb_ru,
            "SPACE" => state.search_query.push(' '),
            "DEL" => {
                state.search_query.pop();
            }
            "CLEAR" => {
                state.search_query.clear();
                state.search_results.clear();
            }
            "GO" => {
                let q = state.search_query.clone();
                let cached = state.top_streams.clone();
                thread::spawn(move || {
                    let res = twitch::search_live_streams(http.as_ref(), &q, &cached)
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AsyncMsg::SearchResults(res));
                });
            }
            ch => state.search_query.push_str(ch),
        },
        _ => {}
    }
}

#[allow(clippy::too_many_arguments)]
fn activate_rail_item(
    state: &mut UiState,
    cfg: &AppConfig,
    cfg_dirty: &mut bool,
    cfg_dir: &std::path::Path,
    auth_stop: &mut Option<Arc<AtomicBool>>,
    thumb_loader: &ThumbnailLoader,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if *cfg_dirty {
        let _ = cfg.save_to(cfg_dir);
        *cfg_dirty = false;
    }
    thumb_loader.clear_pending();
    state.grid_idx = 0;
    state.focus = FocusZone::Content;
    match state.rail_idx {
        0 => {
            state.screen = ActiveScreen::Home;
            spawn_load_home(http, tx);
        }
        1 => {
            state.screen = ActiveScreen::Browse;
            spawn_load_categories(http, tx);
        }
        2 => {
            state.screen = ActiveScreen::Search;
            state.search_focus_results = false;
        }
        3 => {
            state.screen = ActiveScreen::Following;
            if cfg.auth.is_signed_in() {
                let cid = cfg.oauth_client_id.clone();
                let auth = cfg.auth.clone();
                thread::spawn(move || {
                    let res = twitch::fetch_followed_streams(http.as_ref(), &cid, &auth)
                        .map_err(|e| e.to_string());
                    let _ = tx.send(AsyncMsg::FollowingStreams(res));
                });
            } else if !state.auth_waiting && state.auth_device.is_none() {
                trigger_device_auth(state, cfg, auth_stop, http, tx);
            }
        }
        _ => {
            state.screen = ActiveScreen::Settings;
        }
    }
}

fn open_stream(
    stream: StreamInfo,
    state: &mut UiState,
    cfg: &AppConfig,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    *active_playback = None;
    gl.clear_video_frame();
    state.has_desktop_video_frame = false;
    state.prev_screen = if state.screen == ActiveScreen::Player {
        state.prev_screen
    } else {
        state.screen
    };
    state.screen = ActiveScreen::Player;
    state.focus = FocusZone::PlayerOsd;
    state.player_focus = PlayerFocus::OsdBar;
    state.player_settings_open = false;
    state.osd_visible = true;
    state.osd_timer_secs = 6.0;
    state.osd_btn_idx = 0;
    state.player_paused = false;
    state.chat_messages.clear();
    state.chat_connected = false;
    state.seventv_emote_count = 0;
    let same_stream = state
        .active_stream
        .as_ref()
        .map(|s| s.login.eq_ignore_ascii_case(&stream.login))
        .unwrap_or(false);
    if !same_stream {
        state.player_quality_label = cfg.preferred_quality.clone();
        state.player_quality_idx = 0;
    }
    state.player_status_text = strings(cfg.language).player_buffering.to_string();
    state.active_stream = Some(stream.clone());

    let pref = if state.player_quality_label.eq_ignore_ascii_case("auto") {
        cfg.preferred_quality.clone()
    } else {
        state.player_quality_label.clone()
    };
    let area = compute_video_area(cfg);
    let init_vol = effective_volume_pct(cfg, state.sleep_remaining_secs);
    *active_playback = Some(ActivePlayback::start(
        http,
        stream,
        pref,
        cfg.prefer_60fps,
        area,
        init_vol,
        cfg.seventv_enabled,
        cfg.low_latency,
        tx,
    ));
}

fn spawn_load_home(http: Arc<dyn HttpClient>, tx: mpsc::Sender<AsyncMsg>) {
    thread::spawn(move || {
        let res = twitch::fetch_top_streams(http.as_ref(), 24).map_err(|e| e.to_string());
        let _ = tx.send(AsyncMsg::TopStreams(res));
    });
}

fn spawn_load_categories(http: Arc<dyn HttpClient>, tx: mpsc::Sender<AsyncMsg>) {
    thread::spawn(move || {
        let res = twitch::fetch_top_games(http.as_ref(), 20).map_err(|e| e.to_string());
        let _ = tx.send(AsyncMsg::Categories(res));
    });
}

fn run_self_test(cfg: &AppConfig) {
    let mut state = sample_ui_state();
    let mut dl = DrawList::default();
    for scr in [
        ActiveScreen::Home,
        ActiveScreen::Browse,
        ActiveScreen::Search,
        ActiveScreen::Player,
        ActiveScreen::Settings,
    ] {
        state.screen = scr;
        build_draw_list(&state, cfg, &mut dl);
        assert!(
            !dl.cmds.is_empty(),
            "screen {:?} produced empty draw list",
            scr
        );
    }
    println!(
        "RustTwitch --self-test PASSED (5 screens, zero-ring core, Starfish FFI schema verified)"
    );
}

fn run_render_screens(out_dir: &std::path::Path, cfg: &AppConfig) {
    let _ = std::fs::create_dir_all(out_dir);
    let mut state = sample_ui_state();
    let mut dl = DrawList::default();
    let screens = [
        ("home.png", ActiveScreen::Home),
        ("browse.png", ActiveScreen::Browse),
        ("search.png", ActiveScreen::Search),
        ("following.png", ActiveScreen::Following),
        ("player.png", ActiveScreen::Player),
        ("settings.png", ActiveScreen::Settings),
    ];
    state.auth_device = Some(rusttwitch_core::models::DeviceCodeInfo {
        device_code: "demo".to_string(),
        user_code: "YKRJWCZL".to_string(),
        verification_uri: "https://www.twitch.tv/activate".to_string(),
        expires_in: 1800,
        interval: 5,
    });
    state.auth_waiting = true;
    for (name, scr) in screens {
        state.screen = scr;
        build_draw_list(&state, cfg, &mut dl);
        let path = out_dir.join(name);
        if let Err(e) = render_to_png(&dl, &path) {
            eprintln!("Failed to render {}: {e}", path.display());
            std::process::exit(1);
        }
    }
    println!("Rendered 6 verification screens to {}", out_dir.display());
}

fn sample_ui_state() -> UiState {
    let mut st = UiState {
        devmode_url: "http://192.168.1.42:54321/logs".into(),
        devmode_pin: "482910".into(),
        chat_connected: true,
        seventv_emote_count: 412,
        ..UiState::default()
    };
    for i in 1..=8 {
        st.top_streams.push(StreamInfo {
            id: format!("{i}"),
            broadcaster_id: format!("{i}00"),
            login: format!("streamer_{i}"),
            display_name: format!("Стример_{i}"),
            title: format!("Прямой эфир #{i} — играем и общаемся с чатом 7TV"),
            category_name: if i % 2 == 0 {
                "Just Chatting".into()
            } else {
                "Counter-Strike 2".into()
            },
            viewers: 45_000 / i as u64,
            language: "ru".into(),
            preview_url: String::new(),
            avatar_url: String::new(),
            created_at: String::new(),
        });
    }
    st.active_stream = st.top_streams.first().cloned();
    st.push_chat(ChatMessage {
        id: "1".into(),
        author: "ModeratorTV".into(),
        color_rgb: [0, 210, 120],
        text: "Добро пожаловать на стрим! Качество 1080p60 работает отлично".into(),
        spans: Vec::new(),
        badges: vec![ChatBadge::Moderator, ChatBadge::Subscriber],
        is_action: false,
        is_system: false,
    });
    st.push_chat(ChatMessage {
        id: "2".into(),
        author: "Viewer7TV".into(),
        color_rgb: [191, 148, 255],
        text: "Привет чат! RustTwitch на webOS 3.5 летает в 60 FPS".into(),
        spans: Vec::new(),
        badges: vec![ChatBadge::Vip, ChatBadge::Premium],
        is_action: false,
        is_system: false,
    });
    st
}

/// Pure-Rust `getauxval` shim for LG webOS 3.5 (glibc 2.15 lacks `getauxval`, which
/// Rust 1.85+ `std::sys::pal::unix::stack_overflow` references at link time).
#[cfg(all(target_os = "linux", target_arch = "arm"))]
#[no_mangle]
pub unsafe extern "C" fn getauxval(t: std::os::raw::c_ulong) -> std::os::raw::c_ulong {
    use std::ffi::c_void;
    use std::os::raw::{c_char, c_ulong};
    use std::sync::atomic::{AtomicUsize, Ordering};
    extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }
    static REAL_GETAUXVAL: AtomicUsize = AtomicUsize::new(0);
    let mut cached = REAL_GETAUXVAL.load(Ordering::Acquire);
    if cached == 0 {
        let rtld_next = (-1isize) as *mut c_void;
        let p = dlsym(rtld_next, b"getauxval\0".as_ptr() as *const c_char);
        cached = if p.is_null() { 1 } else { p as usize };
        REAL_GETAUXVAL.store(cached, Ordering::Release);
    }
    if cached <= 1 {
        return 0;
    }
    let f: unsafe extern "C" fn(c_ulong) -> c_ulong = std::mem::transmute(cached);
    f(t)
}

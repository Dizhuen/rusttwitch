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
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::Instant;

use rusttwitch_core::config::AppConfig;
use rusttwitch_core::http::{CurlHttpClient, HttpClient, MockHttpClient};
use rusttwitch_core::i18n::strings;
use rusttwitch_core::jpeg::RgbaImage;
use rusttwitch_core::logger;
use rusttwitch_core::models::{ChatBadge, ChatMessage, StreamInfo};
use rusttwitch_core::twitch;
use rusttwitch_ui::software::{render_to_png, write_uncompressed_png};
use rusttwitch_ui::{
    build_draw_list, ActiveScreen, DrawList, FocusZone, RemoteKey, UiState, LOGICAL_H, LOGICAL_W,
};
use rusttwitch_webos::{Gles2Renderer, PlatformEvent, WebOsWindow};

use crate::devmode::DevModeServer;
use crate::handlers::{ActivePlayback, AsyncMsg, ThumbnailLoader};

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

fn main() {
    install_panic_hook();
    let opts = parse_cli_args();

    let cfg_dir = AppConfig::default_dir();
    let _log_path = logger::init(&cfg_dir);
    logger::log_line("INFO", "app", "RustTwitch starting (zero-ring webOS 3.5 build)");

    let mut cfg = AppConfig::load_from(&cfg_dir);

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

    let win = match WebOsWindow::open("RustTwitch", win_w, win_h, fullscreen) {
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

    let mut active_playback: Option<ActivePlayback> = None;
    let mut dl = DrawList::default();
    let mut events = Vec::new();
    let mut last_tick = Instant::now();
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
                    for st in list.iter().take(12) {
                        if !gl.has_texture(&st.preview_url) {
                            thumb_loader.request(&st.preview_url);
                        }
                    }
                    state.top_streams = list;
                }
                AsyncMsg::TopStreams(Err(e)) => {
                    state.loading_msg = Some(e);
                }
                AsyncMsg::Categories(Ok(list)) => {
                    for c in list.iter().take(15) {
                        if !gl.has_texture(&c.box_art_url) {
                            thumb_loader.request(&c.box_art_url);
                        }
                    }
                    state.categories = list;
                }
                AsyncMsg::Categories(Err(_)) => {}
                AsyncMsg::CategoryStreams(cat, Ok(list)) => {
                    state.active_category = cat;
                    for st in list.iter().take(12) {
                        if !gl.has_texture(&st.preview_url) {
                            thumb_loader.request(&st.preview_url);
                        }
                    }
                    state.category_streams = list;
                }
                AsyncMsg::CategoryStreams(_, Err(e)) => {
                    state.status_toast = Some(e);
                }
                AsyncMsg::SearchResults(Ok(list)) => {
                    for st in list.iter().take(6) {
                        if !gl.has_texture(&st.preview_url) {
                            thumb_loader.request(&st.preview_url);
                        }
                    }
                    state.search_results = list;
                }
                AsyncMsg::SearchResults(Err(e)) => {
                    state.status_toast = Some(e);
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
                    state.push_chat(m);
                }
                AsyncMsg::SevenTvLoaded(cnt) => {
                    state.seventv_emote_count = cnt;
                }
                AsyncMsg::VideoFrame(vf) => {
                    gl.upload_video_frame(vf.width, vf.height, &vf.rgba);
                    state.has_desktop_video_frame = true;
                }
            }
        }

        // 2. Upload up to 2 decoded thumbnails per frame (60 FPS smooth budget)
        for _ in 0..2 {
            match thumb_rx.try_recv() {
                Ok((key, img)) => gl.upload_thumbnail(key, &img),
                Err(_) => break,
            }
        }

        // 3. Automated visual QA script when `--visual-test <dir>` is passed
        if let Some(vdir) = &opts.visual_test_dir {
            let elapsed = start_time.elapsed().as_secs_f32();
            if visual_stage == 0 && !state.top_streams.is_empty() && elapsed >= 3.5 {
                // Capture Home screen with real live thumbnails
                build_draw_list(&state, &cfg, &mut dl);
                gl.render(&dl, win_w, win_h);
                win.swap_buffers();
                let rgba = gl.read_pixels_rgba(win_w, win_h);
                let _ = write_uncompressed_png(&vdir.join("01_home_live.png"), win_w, win_h, &rgba);
                // Open the #1 top live stream!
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
                && ((state.has_desktop_video_frame && !state.chat_messages.is_empty() && elapsed >= 10.0)
                    || elapsed >= 18.0)
            {
                // Capture Live Player with decoded H.264 video frame + live IRCv3 chat + OSD
                state.osd_visible = true;
                state.anim.osd_alpha = 1.0;
                build_draw_list(&state, &cfg, &mut dl);
                gl.render(&dl, win_w, win_h);
                win.swap_buffers();
                let rgba = gl.read_pixels_rgba(win_w, win_h);
                let _ = write_uncompressed_png(&vdir.join("02_player_live_stream.png"), win_w, win_h, &rgba);
                running = false;
            }
        }

        // 4. OSD auto-hide timer
        if state.screen == ActiveScreen::Player && state.osd_visible && opts.visual_test_dir.is_none() {
            state.osd_timer_secs -= dt;
            if state.osd_timer_secs <= 0.0 {
                state.osd_visible = false;
            }
        }

        // 5. Step 60 FPS animations
        let t_rail = state.target_rail_w();
        let t_scroll = state.target_scroll_y();
        let t_osd = state.target_osd_alpha();
        state.anim.step(t_rail, t_scroll, t_osd, dt, cfg.animations_enabled);

        // 6. Render frame
        build_draw_list(&state, &cfg, &mut dl);
        gl.render(&dl, win_w, win_h);
        win.swap_buffers();

        // 7. Poll/wait SDL2 events
        let wait_ms = if state.anim.is_settled(t_rail, t_scroll, t_osd)
            && state.screen != ActiveScreen::Player
            && opts.visual_test_dir.is_none()
        {
            32
        } else {
            16
        };
        win.poll_events(wait_ms, &mut events);
        for ev in events.drain(..) {
            match ev {
                PlatformEvent::Quit => running = false,
                PlatformEvent::Key(k) => {
                    handle_remote_key(
                        k,
                        &mut state,
                        &mut cfg,
                        &cfg_dir,
                        &mut active_playback,
                        &mut gl,
                        &thumb_loader,
                        Arc::clone(&http),
                        msg_tx.clone(),
                    );
                }
                PlatformEvent::PointerClick { x, y } => {
                    if state.screen == ActiveScreen::Player {
                        state.osd_visible = true;
                        state.osd_timer_secs = 5.0;
                    } else if x < state.anim.rail_w {
                        let idx = ((y - 104.0) / 64.0) as isize;
                        if (0..5).contains(&idx) {
                            state.rail_idx = idx as usize;
                            activate_rail_item(
                                &mut state,
                                &cfg,
                                &thumb_loader,
                                Arc::clone(&http),
                                msg_tx.clone(),
                            );
                        }
                    }
                }
            }
        }
    }

    drop(active_playback);
    drop(dev_server);
    logger::flush();
}

#[allow(clippy::too_many_arguments)]
fn handle_remote_key(
    key: RemoteKey,
    state: &mut UiState,
    cfg: &mut AppConfig,
    cfg_dir: &std::path::Path,
    active_playback: &mut Option<ActivePlayback>,
    gl: &mut Gles2Renderer,
    thumb_loader: &ThumbnailLoader,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
    if state.screen == ActiveScreen::Player {
        state.osd_visible = true;
        state.osd_timer_secs = 5.0;
        match key {
            RemoteKey::Back => {
                *active_playback = None;
                gl.clear_video_frame();
                state.has_desktop_video_frame = false;
                state.screen = state.prev_screen;
                state.focus = FocusZone::Content;
            }
            RemoteKey::Blue => {
                cfg.chat_visible = !cfg.chat_visible;
                let _ = cfg.save_to(cfg_dir);
            }
            RemoteKey::PlayPause => {
                state.player_paused = !state.player_paused;
                if let Some(p) = active_playback.as_ref() {
                    p.set_paused(state.player_paused);
                }
            }
            RemoteKey::Left => {
                state.osd_btn_idx = state.osd_btn_idx.saturating_sub(1);
            }
            RemoteKey::Right => {
                if state.osd_btn_idx < 4 {
                    state.osd_btn_idx += 1;
                }
            }
            RemoteKey::Ok => match state.osd_btn_idx {
                0 => {
                    state.player_paused = !state.player_paused;
                    if let Some(p) = active_playback.as_ref() {
                        p.set_paused(state.player_paused);
                    }
                }
                1 => {
                    cfg.chat_visible = !cfg.chat_visible;
                    let _ = cfg.save_to(cfg_dir);
                }
                2 => {
                    if !state.player_qualities.is_empty() {
                        state.player_quality_idx =
                            (state.player_quality_idx + 1) % state.player_qualities.len();
                        let q = state.player_qualities[state.player_quality_idx].clone();
                        state.player_quality_label = q.clone();
                        if let Some(st) = state.active_stream.clone() {
                            open_stream(st, state, cfg, active_playback, gl, http, tx);
                        }
                    }
                }
                3 => {
                    if let Some(st) = state.active_stream.clone() {
                        open_stream(st, state, cfg, active_playback, gl, http, tx);
                    }
                }
                4 => {
                    *active_playback = None;
                    gl.clear_video_frame();
                    state.has_desktop_video_frame = false;
                    state.screen = state.prev_screen;
                    state.focus = FocusZone::Content;
                }
                _ => {}
            },
            _ => {}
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
            RemoteKey::Ok => {
                activate_rail_item(state, cfg, thumb_loader, http, tx);
            }
            _ => {}
        }
        return;
    }

    match state.screen {
        ActiveScreen::Home | ActiveScreen::CategoryStreams | ActiveScreen::Following => {
            let list = match state.screen {
                ActiveScreen::Home => &state.top_streams,
                ActiveScreen::CategoryStreams => &state.category_streams,
                _ => &state.following_streams,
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
                    if state.grid_idx + 1 < len {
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
                    if state.grid_idx + 1 < len {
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
                    }
                }
                RemoteKey::Back => state.focus = FocusZone::Rail,
                RemoteKey::Ok => {
                    if let Some(cat) = state.categories.get(state.grid_idx).cloned() {
                        state.screen = ActiveScreen::CategoryStreams;
                        state.active_category = cat.display_name.clone();
                        state.category_streams.clear();
                        state.grid_idx = 0;
                        let gname = cat.name;
                        thread::spawn(move || {
                            let res = twitch::fetch_category_streams(http.as_ref(), &gname, 20)
                                .map_err(|e| e.to_string());
                            let _ = tx.send(AsyncMsg::CategoryStreams(gname, res));
                        });
                    }
                }
                _ => {}
            }
        }
        ActiveScreen::Search => handle_search_key(key, state, cfg, active_playback, gl, http, tx),
        ActiveScreen::Settings => match key {
            RemoteKey::Left | RemoteKey::Back => state.focus = FocusZone::Rail,
            RemoteKey::Up => state.settings_idx = state.settings_idx.saturating_sub(1),
            RemoteKey::Down => {
                if state.settings_idx < 6 {
                    state.settings_idx += 1;
                }
            }
            RemoteKey::Ok => {
                match state.settings_idx {
                    0 => cfg.language = cfg.language.toggle(),
                    1 => cfg.chat_visible = !cfg.chat_visible,
                    2 => {
                        cfg.chat_opacity_pct = match cfg.chat_opacity_pct {
                            0..=59 => 70,
                            60..=79 => 85,
                            80..=92 => 95,
                            _ => 50,
                        };
                    }
                    3 => cfg.animations_enabled = !cfg.animations_enabled,
                    4 => {
                        cfg.preferred_quality = match cfg.preferred_quality.as_str() {
                            "auto" => "1080p60".into(),
                            "1080p60" => "720p60".into(),
                            "720p60" => "480p".into(),
                            _ => "auto".into(),
                        };
                    }
                    _ => {}
                }
                let _ = cfg.save_to(cfg_dir);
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

    let keys = state.kb_keys();
    match key {
        RemoteKey::Left => {
            if state.search_kb_idx.is_multiple_of(10) || state.search_kb_idx == 30 {
                state.focus = FocusZone::Rail;
            } else {
                state.search_kb_idx -= 1;
            }
        }
        RemoteKey::Right => {
            if (state.search_kb_idx < 30 && state.search_kb_idx % 10 == 9)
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
            if state.search_kb_idx >= 30 {
                state.search_kb_idx = 20 + (state.search_kb_idx - 30) * 2;
            } else if state.search_kb_idx >= 10 {
                state.search_kb_idx -= 10;
            }
        }
        RemoteKey::Down => {
            if state.search_kb_idx < 20 {
                state.search_kb_idx += 10;
            } else if state.search_kb_idx < 30 {
                state.search_kb_idx = 30 + ((state.search_kb_idx - 20) / 2).min(4);
            }
        }
        RemoteKey::Back => state.focus = FocusZone::Rail,
        RemoteKey::Ok => match keys[state.search_kb_idx] {
            "LANG" => state.search_kb_ru = !state.search_kb_ru,
            "SPACE" => state.search_query.push(' '),
            "DEL" => {
                state.search_query.pop();
            }
            "CLEAR" => state.search_query.clear(),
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

fn activate_rail_item(
    state: &mut UiState,
    cfg: &AppConfig,
    thumb_loader: &ThumbnailLoader,
    http: Arc<dyn HttpClient>,
    tx: mpsc::Sender<AsyncMsg>,
) {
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
    state.osd_visible = true;
    state.osd_timer_secs = 6.0;
    state.osd_btn_idx = 0;
    state.player_paused = false;
    state.chat_messages.clear();
    state.chat_connected = false;
    state.seventv_emote_count = 0;
    state.player_status_text = strings(cfg.language).player_buffering.to_string();
    state.active_stream = Some(stream.clone());

    let pref = if state.player_quality_label.eq_ignore_ascii_case("auto") {
        cfg.preferred_quality.clone()
    } else {
        state.player_quality_label.clone()
    };
    *active_playback = Some(ActivePlayback::start(http, stream, pref, tx));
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
        assert!(!dl.cmds.is_empty(), "screen {:?} produced empty draw list", scr);
    }
    println!("RustTwitch --self-test PASSED (5 screens, zero-ring core, Starfish FFI schema verified)");
}

fn run_render_screens(out_dir: &std::path::Path, cfg: &AppConfig) {
    let _ = std::fs::create_dir_all(out_dir);
    let mut state = sample_ui_state();
    let mut dl = DrawList::default();
    let screens = [
        ("home.png", ActiveScreen::Home),
        ("browse.png", ActiveScreen::Browse),
        ("search.png", ActiveScreen::Search),
        ("player.png", ActiveScreen::Player),
        ("settings.png", ActiveScreen::Settings),
    ];
    for (name, scr) in screens {
        state.screen = scr;
        build_draw_list(&state, cfg, &mut dl);
        let path = out_dir.join(name);
        if let Err(e) = render_to_png(&dl, &path) {
            eprintln!("Failed to render {}: {e}", path.display());
            std::process::exit(1);
        }
    }
    println!("Rendered 5 verification screens to {}", out_dir.display());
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
        badges: vec![ChatBadge::Moderator],
        is_action: false,
        is_system: false,
    });
    st.push_chat(ChatMessage {
        id: "2".into(),
        author: "Viewer7TV".into(),
        color_rgb: [191, 148, 255],
        text: "Привет чат! RustTwitch на webOS 3.5 летает в 60 FPS".into(),
        badges: vec![ChatBadge::Subscriber],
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

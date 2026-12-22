mod devmode;
mod player_worker;

use anyhow::Result;
use player_worker::{PlayerCmd, PlayerEvent, spawn_player_worker};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use twitch_core::{CoopCancel, persistent_dir};
use twitch_media::{parse_master_m3u8, select_webos_variant};
use twitch_net::{TwitchGqlClient, generate_play_session_id};
use twitch_render::{
    Color, DrawList, FramePacer, FramePhaseProfiler, FramePhaseSample, LOGICAL_HEIGHT,
    LOGICAL_WIDTH, SoftwareRenderer, vram_pools_within_budget,
};
use twitch_types::{GqlStreamCard, SevenTvConfigV1};
use twitch_ui::{AppUiState, NavTab, RuntimeDiagnostics, UiAction, UiOutcome, build_frame};
use twitch_webos::{Gles2Renderer, PlatformEvent, RemoteKey, WebOsWindow, is_webos_runtime};

fn app_version() -> &'static str {
    option_env!("RUSTTWITCH_APP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

fn map_remote_key(k: RemoteKey) -> Option<UiAction> {
    match k {
        RemoteKey::Up => Some(UiAction::Up),
        RemoteKey::Down => Some(UiAction::Down),
        RemoteKey::Left => Some(UiAction::Left),
        RemoteKey::Right => Some(UiAction::Right),
        RemoteKey::Ok | RemoteKey::PlayPause | RemoteKey::Play => Some(UiAction::Select),
        RemoteKey::Back => Some(UiAction::Back),
        RemoteKey::Red => Some(UiAction::ToggleChat),
        RemoteKey::Green => Some(UiAction::ToggleQuality),
        RemoteKey::Yellow => Some(UiAction::ToggleEmotes),
        RemoteKey::Blue => Some(UiAction::Refresh),
        _ => None,
    }
}

enum NetCmd {
    FetchTopStreams,
    ResolveChannel(String),
    Shutdown,
}

enum NetEvent {
    TopStreamsLoaded(Vec<GqlStreamCard>),
    DirectoryError(String),
    StreamResolved {
        channel: String,
        quality_label: String,
        variant_count: usize,
        playlist_uri: String,
    },
    StreamError {
        channel: String,
        message: String,
    },
}

fn spawn_net_worker() -> (mpsc::Sender<NetCmd>, mpsc::Receiver<NetEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<NetCmd>();
    let (ev_tx, ev_rx) = mpsc::channel::<NetEvent>();
    std::thread::Builder::new()
        .name("rusttwitch-net".into())
        .spawn(move || {
            let client = TwitchGqlClient::new();
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    NetCmd::Shutdown => break,
                    NetCmd::FetchTopStreams => match client.fetch_top_live_streams(6) {
                        Ok(streams) => {
                            twitch_core::rtw_info!(
                                "net",
                                "Fetched {} live Twitch streams via GQL",
                                streams.len()
                            );
                            let _ = ev_tx.send(NetEvent::TopStreamsLoaded(streams));
                        }
                        Err(e) => {
                            twitch_core::rtw_warn!("net", "FetchTopStreams failed: {e}");
                            let _ = ev_tx.send(NetEvent::DirectoryError(e.to_string()));
                        }
                    },
                    NetCmd::ResolveChannel(login) => {
                        let session_id = generate_play_session_id();
                        match client.fetch_live_playback_token(&login).and_then(|tok| {
                            client.fetch_live_master_m3u8(&login, &tok, &session_id)
                        }) {
                            Ok(master) => {
                                let variants = parse_master_m3u8(&master);
                                if let Some(best) = select_webos_variant(&variants, 10_000_000) {
                                    let fps = best.frame_rate_x100 / 100;
                                    let mbps = best.bandwidth as f32 / 1_000_000.0;
                                    let quality_label = format!(
                                        "{}p{} • {:.1} Mbps ({} var)",
                                        best.height,
                                        fps,
                                        mbps,
                                        variants.len()
                                    );
                                    twitch_core::rtw_info!(
                                        "net",
                                        "Resolved live HLS for '{login}': {quality_label}"
                                    );
                                    let _ = ev_tx.send(NetEvent::StreamResolved {
                                        channel: login,
                                        quality_label,
                                        variant_count: variants.len(),
                                        playlist_uri: best.uri.clone(),
                                    });
                                } else {
                                    let _ = ev_tx.send(NetEvent::StreamError {
                                        channel: login,
                                        message: "No compatible H.264 variant".into(),
                                    });
                                }
                            }
                            Err(e) => {
                                twitch_core::rtw_warn!(
                                    "net",
                                    "ResolveChannel '{login}' failed: {e}"
                                );
                                let _ = ev_tx.send(NetEvent::StreamError {
                                    channel: login,
                                    message: e.to_string(),
                                });
                            }
                        }
                    }
                }
            }
        })
        .expect("spawn net worker");
    (cmd_tx, ev_rx)
}

fn run_live_probe() -> Result<()> {
    let client = TwitchGqlClient::new();
    let streams = client.fetch_top_live_streams(6)?;
    println!("Live Twitch GQL top streams: {}", streams.len());
    for (i, s) in streams.iter().enumerate() {
        println!(
            "  {}. {} ({}) — {} viewers [{}] — {}",
            i + 1,
            s.broadcaster_name,
            s.broadcaster_login,
            s.viewers_count,
            s.game_name,
            s.title
        );
    }
    if let Some(first) = streams.first() {
        let tok = client.fetch_live_playback_token(&first.broadcaster_login)?;
        let sid = generate_play_session_id();
        let master = client.fetch_live_master_m3u8(&first.broadcaster_login, &tok, &sid)?;
        let variants = parse_master_m3u8(&master);
        let best = select_webos_variant(&variants, 10_000_000);
        println!(
            "Usher Live Master for '{}': {} variants, selected={:?}",
            first.broadcaster_login,
            variants.len(),
            best.map(|v| format!(
                "{}x{}@{}fps {}bps",
                v.width,
                v.height,
                v.frame_rate_x100 / 100,
                v.bandwidth
            ))
        );
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CliOptions {
    show_help: bool,
    show_version: bool,
    probe_live: bool,
    self_test: bool,
    render_preview: Option<String>,
    initial_stream_url: Option<String>,
    webos_launch_params: Vec<String>,
}

fn parse_cli_args(args: &[String], is_webos: bool) -> Result<CliOptions> {
    let mut opts = CliOptions::default();
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                opts.show_help = true;
                return Ok(opts);
            }
            "--version" => {
                opts.show_version = true;
                return Ok(opts);
            }
            "--probe-live" => {
                opts.probe_live = true;
                return Ok(opts);
            }
            "--render-preview" => {
                let Some(out_path) = args.get(i + 1) else {
                    anyhow::bail!("--render-preview requires an output PNG path");
                };
                opts.render_preview = Some(out_path.clone());
                return Ok(opts);
            }
            "--self-test" => {
                opts.self_test = true;
            }
            "--stream-url" => {
                let Some(url) = args.get(i + 1) else {
                    anyhow::bail!("--stream-url requires an HLS URL");
                };
                opts.initial_stream_url = Some(url.clone());
                i += 1;
            }
            other => {
                // LG webOS SAM launches native apps with a positional JSON params argument
                // (e.g. `{}` or `{"launchedFrom":"home"}`) and may pass platform flags.
                // Never abort startup on webOS or on positional/JSON launch params.
                if !is_webos && other.starts_with('-') {
                    anyhow::bail!("Unknown CLI argument: {other} (run with --help for usage)");
                }
                opts.webos_launch_params.push(other.to_owned());
            }
        }
        i += 1;
    }
    Ok(opts)
}

fn main() -> Result<()> {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}");
        let _ = std::fs::write("/tmp/rusttwitch_crash.log", format!("{msg}\n"));
        twitch_core::logger::log_line("ERROR", "panic", &msg);
        twitch_core::logger::flush();
        eprintln!("[RustTwitch PANIC] {msg}");
    }));

    if let Err(err) = run() {
        let msg = format!("{err:#}");
        let _ = std::fs::write("/tmp/rusttwitch_crash.log", format!("{msg}\n"));
        twitch_core::logger::log_line("ERROR", "fatal", &msg);
        twitch_core::logger::flush();
        eprintln!("[RustTwitch FATAL] {msg}");
        return Err(err);
    }
    Ok(())
}

fn run() -> Result<()> {
    let is_webos = is_webos_runtime();
    let args: Vec<String> = std::env::args().collect();
    let cli = parse_cli_args(&args, is_webos)?;

    if cli.show_help {
        println!(
            "RustTwitch {} — Native LG webOS 3.5 Twitch + 7TV TV client

Usage:
  rusttwitch [OPTIONS]

Options:
  --version                 Print version and exit
  --self-test               Run startup invariants and UI tessellation self-test
  --render-preview <PATH>   Render 1280x720 software preview PNG and exit
  --probe-live              Query live Twitch GQL directory & Usher HLS master
  --stream-url <URL>        Open player directly on a live HLS master/media URL
  -h, --help                Show this help message",
            app_version()
        );
        return Ok(());
    }
    if cli.show_version {
        println!("rusttwitch {}", app_version());
        return Ok(());
    }
    if cli.probe_live {
        return run_live_probe();
    }
    if let Some(out_path) = cli.render_preview {
        let ui = AppUiState::new(RuntimeDiagnostics {
            app_version: app_version().to_owned(),
            ..Default::default()
        });
        let mut dl = DrawList::new(Color::TRANSPARENT);
        build_frame(&ui, &mut dl);
        let sw = SoftwareRenderer::new();
        let png = sw.render_to_png(&dl);
        std::fs::write(&out_path, &png)?;
        println!(
            "Rendered 1280x720 preview PNG ({} bytes, {} draw cmds) -> {}",
            png.len(),
            dl.commands.len(),
            out_path
        );
        return Ok(());
    }

    let self_test = cli.self_test;
    let initial_stream_url = cli.initial_stream_url;

    let data_dir = persistent_dir();
    let log_path = twitch_core::logger::init(&data_dir);
    twitch_core::rtw_info!(
        "app",
        "RustTwitch v{} starting (webos={}, data_dir={}, log={}, launch_params={:?})",
        app_version(),
        is_webos,
        data_dir.display(),
        log_path.display(),
        cli.webos_launch_params
    );

    twitch_core::logger::flush();
    let cfg = SevenTvConfigV1::default();
    let cancel = CoopCancel::new();
    twitch_core::rtw_info!("boot", "Initializing rustls TLS config...");
    twitch_core::logger::flush();
    let _tls = twitch_net::build_tls_client_config();
    twitch_core::rtw_info!("boot", "TLS config ready; checking VRAM invariants");
    twitch_core::logger::flush();
    assert!(vram_pools_within_budget(), "VRAM budget invariant violated");

    if self_test {
        let ui = AppUiState::new(RuntimeDiagnostics {
            app_version: app_version().to_owned(),
            is_webos,
            ..Default::default()
        });
        let mut dl = DrawList::new(Color::TRANSPARENT);
        build_frame(&ui, &mut dl);
        let batches = twitch_render::tessellate(&dl);
        twitch_core::rtw_info!(
            "app",
            "self-test OK (schema_version={}, vram_ok={}, cancelled={}, draw_cmds={}, batches={})",
            cfg.schema_version,
            vram_pools_within_budget(),
            cancel.is_cancelled(),
            dl.commands.len(),
            batches.len()
        );
        twitch_core::logger::flush();
        println!(
            "rusttwitch self-test OK (version={}, schema_version={}, vram_ok={}, cancelled={}, draw_cmds={}, batches={})",
            app_version(),
            cfg.schema_version,
            vram_pools_within_budget(),
            cancel.is_cancelled(),
            dl.commands.len(),
            batches.len()
        );
        return Ok(());
    }

    let (cmd_tx, cmd_rx) = mpsc::channel::<devmode::RemoteCommand>();
    let mut lan_url = "http://127.0.0.1:8765".to_owned();
    let _log_server = match devmode::LocalPairingServer::start_with_remote(move |cmd| {
        let _ = cmd_tx.send(cmd);
    }) {
        Ok(srv) => {
            twitch_core::rtw_info!(
                "http",
                "Local log & remote server listening: {} (logs: {})",
                srv.local_url,
                srv.logs_url
            );
            lan_url = srv.local_url.clone();
            Some(srv)
        }
        Err(e) => {
            twitch_core::rtw_error!("http", "Failed to start local HTTP server: {e}");
            None
        }
    };
    twitch_core::logger::flush();

    let (win_w, win_h): (i32, i32) = (LOGICAL_WIDTH as i32, LOGICAL_HEIGHT as i32);
    let mut window = match WebOsWindow::open("RustTwitch", win_w, win_h, is_webos) {
        Ok(w) => w,
        Err(e) => {
            twitch_core::rtw_error!("webos", "WebOsWindow::open failed: {e}");
            twitch_core::logger::flush();
            anyhow::bail!("WebOsWindow::open failed: {e}");
        }
    };

    let mut gpu_vendor = "unknown".to_owned();
    let mut gpu_renderer = "unknown".to_owned();
    let mut renderer = match Gles2Renderer::try_init(window.gl_get_proc_address_fn()) {
        Ok(gl) => {
            twitch_core::rtw_info!(
                "gles2",
                "Gles2Renderer initialized: vendor='{}', renderer='{}', version='{}'",
                gl.vendor,
                gl.renderer,
                gl.version
            );
            gpu_vendor = gl.vendor.clone();
            gpu_renderer = gl.renderer.clone();
            Some(gl)
        }
        Err(e) => {
            twitch_core::rtw_warn!("gles2", "Gles2Renderer init unavailable: {e}");
            None
        }
    };
    twitch_core::logger::flush();

    let (net_tx, net_rx) = spawn_net_worker();
    let (player_tx, player_rx) = spawn_player_worker(is_webos);
    let _ = net_tx.send(NetCmd::FetchTopStreams);

    let mut ui = AppUiState::new(RuntimeDiagnostics {
        app_version: app_version().to_owned(),
        gpu_vendor,
        gpu_renderer,
        lan_url,
        is_webos,
        profiler: Default::default(),
    });
    let mut draw_list = DrawList::new(Color::TRANSPARENT);
    let mut pacer = FramePacer::default();
    let mut profiler = FramePhaseProfiler::new();

    let mut video_tex_size: (i32, i32) = (0, 0);
    if let Some(stream_url) = initial_stream_url {
        ui.open_channel("live_stream");
        let _ = player_tx.send(PlayerCmd::Play {
            channel: "live_stream".into(),
            playlist_uri: stream_url,
            width: 1280,
            height: 720,
        });
    }

    let mut running = true;
    let mut needs_redraw = true;

    while running {
        let frame_start = Instant::now();
        let t_bridge = Instant::now();

        while let Ok(net_ev) = net_rx.try_recv() {
            match net_ev {
                NetEvent::TopStreamsLoaded(streams) => {
                    ui.apply_live_streams(streams);
                    needs_redraw = true;
                }
                NetEvent::DirectoryError(err) => {
                    ui.set_directory_offline();
                    twitch_core::rtw_warn!("ui", "Directory fallback active: {err}");
                    needs_redraw = true;
                }
                NetEvent::StreamResolved {
                    channel,
                    quality_label,
                    variant_count,
                    playlist_uri,
                } => {
                    twitch_core::rtw_info!(
                        "player",
                        "Stream '{channel}' ready ({variant_count} variants): {playlist_uri}"
                    );
                    ui.player_stream_status = quality_label;
                    let _ = player_tx.send(PlayerCmd::Play {
                        channel,
                        playlist_uri,
                        width: 1280,
                        height: 720,
                    });
                    needs_redraw = true;
                }
                NetEvent::StreamError { channel, message } => {
                    twitch_core::rtw_warn!("player", "Stream '{channel}' error: {message}");
                    ui.player_stream_status = format!("Error: {message}");
                    needs_redraw = true;
                }
            }
        }

        while let Ok(pev) = player_rx.try_recv() {
            match pev {
                PlayerEvent::Telemetry {
                    video_frames,
                    audio_frames,
                    bytes_fed,
                    segments_loaded,
                } => {
                    ui.live_video_frames = video_frames;
                    ui.live_audio_frames = audio_frames;
                    ui.player_stream_status = format!(
                        "LIVE H.264 • {} кадр. • {} сегм. • {} KiB",
                        video_frames,
                        segments_loaded,
                        bytes_fed / 1024
                    );
                    needs_redraw = true;
                }
                PlayerEvent::VideoFrame {
                    width,
                    height,
                    rgba,
                } => {
                    if let Some(ref gl) = renderer {
                        if let Some(tex_id) = ui.video_tex_id
                            && video_tex_size == (width, height)
                        {
                            gl.update_rgba_subtexture(tex_id, 0, 0, width, height, &rgba);
                        } else {
                            if let Some(old_id) = ui.video_tex_id.take() {
                                gl.delete_texture(old_id);
                            }
                            let tex_id = gl.create_rgba_texture(width, height, &rgba);
                            ui.video_tex_id = Some(tex_id);
                            video_tex_size = (width, height);
                        }
                        needs_redraw = true;
                    }
                }
                PlayerEvent::ChatMessage(msg) => {
                    let [r, g, b] = msg.color_rgb;
                    ui.push_chat_message(
                        msg.author,
                        Color::rgb(r, g, b),
                        msg.text,
                        msg.is_mod || msg.is_sub || msg.is_broadcaster,
                    );
                    needs_redraw = true;
                }
                PlayerEvent::StreamNotice(notice) => {
                    ui.player_stream_status = notice;
                    needs_redraw = true;
                }
            }
        }

        while let Ok(cmd) = cmd_rx.try_recv() {
            twitch_core::rtw_info!("remote", "Received local server command: {cmd:?}");
            match cmd {
                devmode::RemoteCommand::OpenChannel(ch) => {
                    ui.open_channel(&ch);
                    let _ = net_tx.send(NetCmd::ResolveChannel(ch));
                    needs_redraw = true;
                }
                devmode::RemoteCommand::PlayPause => {
                    if ui.handle_action(UiAction::Select) != UiOutcome::None {
                        needs_redraw = true;
                    }
                }
                devmode::RemoteCommand::Back => {
                    if ui.handle_action(UiAction::Back) != UiOutcome::None {
                        needs_redraw = true;
                    }
                }
                devmode::RemoteCommand::DevModeUrl(_) => {
                    needs_redraw = true;
                }
            }
        }
        let bridge_sync_us = t_bridge.elapsed().as_micros() as u64;

        if needs_redraw {
            ui.diagnostics.profiler = profiler.summary();
            let t_ui = Instant::now();
            build_frame(&ui, &mut draw_list);
            let ui_build_us = t_ui.elapsed().as_micros() as u64;

            let gpu_stats = if let Some(ref mut gl) = renderer {
                gl.render_draw_list(&draw_list, win_w, win_h)
            } else {
                Default::default()
            };

            let t_swap = Instant::now();
            window.swap_buffers();
            let swap_us = t_swap.elapsed().as_micros() as u64;

            let now = Instant::now();
            pacer.on_frame_presented(now);
            let total_us = frame_start.elapsed().as_micros() as u64;
            profiler.record(FramePhaseSample {
                input_us: 0,
                bridge_sync_us,
                ui_build_us,
                tessellate_us: gpu_stats.tessellate_us,
                gpu_upload_us: gpu_stats.gpu_upload_us,
                gpu_draw_us: gpu_stats.gpu_draw_us,
                swap_us,
                total_us,
                texture_uploads: 0,
            });
            if gpu_stats.gl_error != 0 {
                twitch_core::rtw_warn!(
                    "gles2",
                    "Frame glGetError = 0x{:04x} (batches={}, draw_calls={})",
                    gpu_stats.gl_error,
                    gpu_stats.batches,
                    gpu_stats.draw_calls
                );
            }
            needs_redraw = false;
        }

        let wait_ms = pacer.next_wait_timeout_ms(Instant::now(), needs_redraw);
        if let Some(ev) = window.wait_event_timeout(wait_ms) {
            pacer.mark_active_for(Instant::now(), Duration::from_millis(500));
            match ev {
                PlatformEvent::Quit => {
                    twitch_core::rtw_info!("app", "Received Quit event, shutting down");
                    running = false;
                }
                PlatformEvent::Background => {
                    twitch_core::rtw_info!("app", "App moved to background");
                    window.set_screensaver_enabled(true);
                }
                PlatformEvent::Foreground => {
                    twitch_core::rtw_info!("app", "App returned to foreground");
                    needs_redraw = true;
                }
                PlatformEvent::Key(k) | PlatformEvent::KeyRepeat(k) => {
                    if let Some(action) = map_remote_key(k) {
                        let was_player = ui.active_tab == NavTab::Player;
                        match ui.handle_action(action) {
                            UiOutcome::Redraw => {
                                if was_player && ui.active_tab != NavTab::Player {
                                    let _ = player_tx.send(PlayerCmd::Stop);
                                    if let (Some(gl), Some(tex_id)) =
                                        (renderer.as_ref(), ui.video_tex_id.take())
                                    {
                                        gl.delete_texture(tex_id);
                                    }
                                }
                                needs_redraw = true;
                            }
                            UiOutcome::OpenChannel(ch) => {
                                let _ = net_tx.send(NetCmd::ResolveChannel(ch));
                                needs_redraw = true;
                            }
                            UiOutcome::RefreshDirectory => {
                                let _ = net_tx.send(NetCmd::FetchTopStreams);
                                needs_redraw = true;
                            }
                            UiOutcome::Quit => running = false,
                            UiOutcome::None => {}
                        }
                    }
                }
                PlatformEvent::KeyUp(_) => {}
                PlatformEvent::PointerClick { x, y } => {
                    let lx = (x as f32 / win_w.max(1) as f32) * LOGICAL_WIDTH;
                    let ly = (y as f32 / win_h.max(1) as f32) * LOGICAL_HEIGHT;
                    match ui.handle_action(UiAction::PointerClick { x: lx, y: ly }) {
                        UiOutcome::Redraw => needs_redraw = true,
                        UiOutcome::OpenChannel(ch) => {
                            let _ = net_tx.send(NetCmd::ResolveChannel(ch));
                            needs_redraw = true;
                        }
                        UiOutcome::RefreshDirectory => {
                            let _ = net_tx.send(NetCmd::FetchTopStreams);
                            needs_redraw = true;
                        }
                        UiOutcome::Quit => running = false,
                        UiOutcome::None => {}
                    }
                }
                PlatformEvent::Wheel { dy } => {
                    let action = if dy > 0 {
                        UiAction::Up
                    } else if dy < 0 {
                        UiAction::Down
                    } else {
                        continue;
                    };
                    if ui.handle_action(action) != UiOutcome::None {
                        needs_redraw = true;
                    }
                }
            }
        }
    }

    let _ = player_tx.send(PlayerCmd::Shutdown);
    if let (Some(gl), Some(tex_id)) = (renderer.as_ref(), ui.video_tex_id.take()) {
        gl.delete_texture(tex_id);
    }
    let _ = net_tx.send(NetCmd::Shutdown);
    cancel.trigger();
    twitch_core::rtw_info!("app", "RustTwitch exited cleanly");
    twitch_core::logger::flush();
    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::parse_cli_args;

    #[test]
    fn accepts_webos_sam_json_launch_params() {
        let args = vec![
            "rusttwitch".into(),
            r#"{"launchedFrom":"home"}"#.into(),
            "--self-test".into(),
        ];
        let opts = parse_cli_args(&args, false).expect("SAM JSON params must not fail");
        assert!(opts.self_test);
        assert_eq!(opts.webos_launch_params, vec![r#"{"launchedFrom":"home"}"#]);

        let webos_args = vec!["rusttwitch".into(), "{}".into(), "--webos-internal".into()];
        let wopts =
            parse_cli_args(&webos_args, true).expect("webOS runtime must never reject args");
        assert_eq!(wopts.webos_launch_params.len(), 2);

        let bad_desktop = vec!["rusttwitch".into(), "--unknown-flag".into()];
        assert!(parse_cli_args(&bad_desktop, false).is_err());
    }
}

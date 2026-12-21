mod devmode;

use anyhow::Result;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use twitch_core::{CoopCancel, persistent_dir};
use twitch_render::{
    Color, DrawList, FramePacer, FramePhaseProfiler, FramePhaseSample, LOGICAL_HEIGHT,
    LOGICAL_WIDTH, SoftwareRenderer, vram_pools_within_budget,
};
use twitch_types::SevenTvConfigV1;
use twitch_ui::{AppUiState, RuntimeDiagnostics, UiAction, UiOutcome, build_frame};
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
        _ => None,
    }
}

fn main() -> Result<()> {
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("{info}");
        let _ = std::fs::write("/tmp/rusttwitch_crash.log", format!("{msg}\n"));
        twitch_core::logger::log_line("ERROR", "panic", &msg);
        twitch_core::logger::flush();
        eprintln!("[RustTwitch PANIC] {msg}");
    }));

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("rusttwitch {}", app_version());
        return Ok(());
    }

    if let Some(pos) = args.iter().position(|a| a == "--render-preview")
        && let Some(out_path) = args.get(pos + 1)
    {
        let ui = AppUiState::new(RuntimeDiagnostics {
            app_version: app_version().to_owned(),
            ..Default::default()
        });
        let mut dl = DrawList::new(Color::TRANSPARENT);
        build_frame(&ui, &mut dl);
        let sw = SoftwareRenderer::new();
        let png = sw.render_to_png(&dl);
        std::fs::write(out_path, &png)?;
        println!(
            "Rendered 1280x720 preview PNG ({} bytes, {} draw cmds) -> {}",
            png.len(),
            dl.commands.len(),
            out_path
        );
        return Ok(());
    }

    let data_dir = persistent_dir();
    let log_path = twitch_core::logger::init(&data_dir);
    let is_webos = is_webos_runtime();
    twitch_core::rtw_info!(
        "app",
        "RustTwitch v{} starting (webos={}, data_dir={}, log={})",
        app_version(),
        is_webos,
        data_dir.display(),
        log_path.display()
    );

    let cfg = SevenTvConfigV1::default();
    let cancel = CoopCancel::new();
    let _tls = twitch_net::build_tls_client_config();
    assert!(vram_pools_within_budget(), "VRAM budget invariant violated");

    if args.iter().any(|a| a == "--self-test") {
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
            return Ok(());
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

    let mut running = true;
    let mut needs_redraw = true;

    while running {
        let frame_start = Instant::now();
        let t_bridge = Instant::now();
        while let Ok(cmd) = cmd_rx.try_recv() {
            twitch_core::rtw_info!("remote", "Received local server command: {cmd:?}");
            match cmd {
                devmode::RemoteCommand::OpenChannel(ch) => {
                    ui.open_channel(&ch);
                    needs_redraw = true;
                }
                devmode::RemoteCommand::PlayPause => {
                    if ui.handle_action(UiAction::Select) == UiOutcome::Redraw {
                        needs_redraw = true;
                    }
                }
                devmode::RemoteCommand::Back => {
                    if ui.handle_action(UiAction::Back) == UiOutcome::Redraw {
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
                        match ui.handle_action(action) {
                            UiOutcome::Redraw => needs_redraw = true,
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
                    if ui.handle_action(action) == UiOutcome::Redraw {
                        needs_redraw = true;
                    }
                }
            }
        }
    }

    cancel.trigger();
    twitch_core::rtw_info!("app", "RustTwitch exited cleanly");
    twitch_core::logger::flush();
    Ok(())
}

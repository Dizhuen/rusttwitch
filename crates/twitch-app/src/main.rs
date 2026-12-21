mod devmode;

use anyhow::Result;
use std::sync::mpsc;
use twitch_core::{CoopCancel, persistent_dir};
use twitch_render::vram_pools_within_budget;
use twitch_types::SevenTvConfigV1;
use twitch_webos::{Gles2BasicContext, PlatformEvent, RemoteKey, WebOsWindow, is_webos_runtime};

fn app_version() -> &'static str {
    option_env!("RUSTTWITCH_APP_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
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
        twitch_core::rtw_info!(
            "app",
            "self-test OK (schema_version={}, vram_ok={}, cancelled={})",
            cfg.schema_version,
            vram_pools_within_budget(),
            cancel.is_cancelled()
        );
        twitch_core::logger::flush();
        println!(
            "rusttwitch self-test OK (version={}, schema_version={}, vram_ok={}, cancelled={})",
            app_version(),
            cfg.schema_version,
            vram_pools_within_budget(),
            cancel.is_cancelled()
        );
        return Ok(());
    }

    let (cmd_tx, cmd_rx) = mpsc::channel::<devmode::RemoteCommand>();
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
            Some(srv)
        }
        Err(e) => {
            twitch_core::rtw_error!("http", "Failed to start local HTTP server: {e}");
            None
        }
    };
    twitch_core::logger::flush();

    let (win_w, win_h): (i32, i32) = if is_webos { (1280, 720) } else { (1920, 1080) };
    let mut window = match WebOsWindow::open("RustTwitch", win_w, win_h, is_webos) {
        Ok(w) => w,
        Err(e) => {
            twitch_core::rtw_error!("webos", "WebOsWindow::open failed: {e}");
            twitch_core::logger::flush();
            return Ok(());
        }
    };

    let gles = match Gles2BasicContext::try_init() {
        Ok(gl) => {
            twitch_core::rtw_info!(
                "gles2",
                "GLES2 initialized: vendor='{}', renderer='{}', version='{}'",
                gl.vendor,
                gl.renderer,
                gl.version
            );
            Some(gl)
        }
        Err(e) => {
            twitch_core::rtw_warn!("gles2", "GLES2 init unavailable: {e}");
            None
        }
    };
    twitch_core::logger::flush();

    let mut running = true;
    let mut needs_redraw = true;

    while running {
        while let Ok(cmd) = cmd_rx.try_recv() {
            twitch_core::rtw_info!("remote", "Received local server command: {cmd:?}");
            needs_redraw = true;
        }

        if needs_redraw {
            if let Some(ref gl) = gles {
                // Twitch dark background #0E0E10
                gl.clear_frame(win_w, win_h, 14.0 / 255.0, 14.0 / 255.0, 16.0 / 255.0, 1.0);
            }
            window.swap_buffers();
            needs_redraw = false;
        }

        if let Some(ev) = window.wait_event_timeout(16) {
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
                PlatformEvent::Key(RemoteKey::Back) => {
                    twitch_core::rtw_info!("input", "Remote Back pressed");
                    needs_redraw = true;
                }
                PlatformEvent::Key(k) => {
                    twitch_core::rtw_info!("input", "Key pressed: {k:?}");
                    needs_redraw = true;
                }
                PlatformEvent::KeyRepeat(k) => {
                    twitch_core::rtw_debug!("input", "Key repeat: {k:?}");
                }
                PlatformEvent::KeyUp(_) => {}
                PlatformEvent::PointerClick { x, y } => {
                    twitch_core::rtw_info!("input", "Pointer click at ({x}, {y})");
                    needs_redraw = true;
                }
                PlatformEvent::Wheel { dy } => {
                    twitch_core::rtw_debug!("input", "Wheel delta: {dy}");
                }
            }
        }
    }

    cancel.trigger();
    twitch_core::rtw_info!("app", "RustTwitch exited cleanly");
    twitch_core::logger::flush();
    Ok(())
}

use anyhow::Result;
use twitch_core::CoopCancel;
use twitch_render::vram_pools_within_budget;
use twitch_types::SevenTvConfigV1;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("rusttwitch {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let cfg = SevenTvConfigV1::default();
    let cancel = CoopCancel::new();
    let _tls = twitch_net::build_tls_client_config();
    assert!(vram_pools_within_budget(), "VRAM budget invariant violated");

    if args.iter().any(|a| a == "--self-test") {
        println!(
            "rusttwitch self-test OK (schema_version={}, vram_ok={}, cancelled={})",
            cfg.schema_version,
            vram_pools_within_budget(),
            cancel.is_cancelled()
        );
        return Ok(());
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;

    rt.block_on(async move {
        cancel.trigger();
    });

    Ok(())
}

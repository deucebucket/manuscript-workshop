//! `ws serve`
use crate::Ctx;
use tokio::sync::broadcast;
use ws_api::AppState;

/// Events buffered for live streams that read slowly.
const BUS_CAPACITY: usize = 1024;

/// Log to stderr (systemd's journal captures it): `info` unless `RUST_LOG` says otherwise.
fn init_logging() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).with_ansi(false).try_init();
}

pub fn run(ctx: Ctx, reload: crate::Reloader) -> Result<(), Box<dyn std::error::Error>> {
    init_logging();
    let store = ctx.open_store()?;
    let (bus, _) = broadcast::channel(BUS_CAPACITY);
    let state = AppState::new(store, ctx.cfg, bus).with_config_path(ctx.config_path.clone());
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    runtime.block_on(async move {
        // SIGHUP re-reads the safe parts of the config (see `ws_api::reload`).
        #[cfg(unix)]
        {
            let watched = state.clone();
            tokio::spawn(async move {
                if let Err(e) = ws_api::reload::watch_sighup(watched, reload).await {
                    tracing::error!("SIGHUP reload unavailable: {e}");
                }
            });
        }
        #[cfg(not(unix))]
        let _ = reload;
        // Goes through `serve`, which also runs the cross-process log poller.
        ws_api::serve(state).await
    })?;
    Ok(())
}

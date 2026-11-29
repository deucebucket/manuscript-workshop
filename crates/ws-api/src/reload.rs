//! Re-reading the config while the server runs (SIGHUP).
//!
//! Only parts that are safe to swap under live requests are taken from the new file:
//!
//! - `[counts]` (the fields offered on each page),
//! - `[assistant] label` (the `chat_label` of `GET /api/features`),
//! - `[layers] prerender` (the filter list of `GET /api/features` and the quick partial render),
//! - `[views]` (which views the web app offers).
//!
//! Everything else (listeners, auth mode and logins, directories, programs to run, import limits)
//! is fixed at start: a change to it is reported in the log and needs a restart. A file that no
//! longer loads changes nothing.
use crate::config::{Config, CountsConfig, ViewsConfig};
use crate::AppState;

/// The config parts [`apply`] can change while the server runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Live {
    pub counts: CountsConfig,
    pub chat_label: Option<String>,
    pub prerender: Vec<String>,
    pub views: ViewsConfig,
}

impl Live {
    pub fn from_config(cfg: &Config) -> Live {
        Live {
            counts: cfg.counts.clone(),
            chat_label: cfg.chat_label(),
            prerender: cfg.layers.as_ref().map(|l| l.prerender.clone()).unwrap_or_default(),
            views: cfg.views.clone(),
        }
    }
}

/// What a reload did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The safe parts changed and were applied.
    pub applied: bool,
    /// Something outside the safe parts differs from the running config (it needs a restart).
    pub needs_restart: bool,
}

/// `cfg` with the live parts blanked, so two configs can be compared on the rest.
fn fixed_part(cfg: &Config) -> String {
    let mut c = cfg.clone();
    c.counts = CountsConfig::default();
    c.views = ViewsConfig::default();
    if let Some(a) = &mut c.assistant {
        a.label = None;
    }
    if let Some(l) = &mut c.layers {
        l.prerender.clear();
    }
    format!("{c:?}")
}

/// Take the safe parts of `new` into the running state.
pub fn apply(state: &AppState, new: &Config) -> Outcome {
    let mut next = Live::from_config(new);
    if state.cfg.assistant.is_none() {
        // A label means nothing without the assistant the server started with.
        next.chat_label = None;
    }
    if !state.cfg.layers_enabled() {
        next.prerender.clear();
    }
    let needs_restart = fixed_part(&state.cfg) != fixed_part(new);
    let mut live = state.live.write().unwrap_or_else(|e| e.into_inner());
    let applied = *live != next;
    *live = next;
    Outcome { applied, needs_restart }
}

/// Reload with `load` on every SIGHUP, for as long as it is polled. Errors are logged and the
/// running config is kept.
#[cfg(unix)]
pub async fn watch_sighup<F>(state: AppState, load: F) -> std::io::Result<()>
where
    F: Fn() -> Result<Config, Box<dyn std::error::Error + Send + Sync>> + Send + 'static,
{
    use tokio::signal::unix::{signal, SignalKind};
    let mut hup = signal(SignalKind::hangup())?;
    while hup.recv().await.is_some() {
        match load() {
            Ok(cfg) => {
                let out = apply(&state, &cfg);
                tracing::info!(applied = out.applied, "config re-read on SIGHUP (counts, chat label, layer list, views)");
                if out.needs_restart {
                    tracing::warn!("the config has changes outside counts, chat label, layer list and views; restart to apply them");
                    eprintln!("ws: config changes outside [counts], [assistant] label, [layers] prerender and [views] need a restart");
                }
            }
            Err(e) => {
                tracing::error!("config not re-read: {e}");
                eprintln!("ws: config not re-read, keeping the running one: {e}");
            }
        }
    }
    Ok(())
}

//! HTTP API for the manuscript workshop.
//!
//! Two routers with the same API, one per listener, differing only in how
//! the caller is identified (see [`auth`]) and in that the browser router
//! also serves the web app (see [`routes`]).
pub mod auth;
mod auth_page;
mod config;
mod library_watch;
pub mod reload;
mod routes;
pub mod security_headers;
mod routes_addons;
mod routes_bundle;
mod routes_features;
pub mod paths;
mod csv;
mod routes_counts;
mod error;
mod layers;
mod layers_builtin;
mod routes_annotations;
mod assistant_sources;
mod routes_chat;
mod routes_events;
mod routes_import;
mod routes_remove;
mod routes_texts;
mod routes_upload;
mod import_view;
mod importer;
mod importer_ops;
mod inbox;
pub mod addon_import;
pub mod fontcheck;
pub mod fontguard;
pub mod fontpack;
mod routes_library;
mod routes_records;
mod routes_items;
mod routes_symbols;
mod routes_overlays;
mod routes_tiles;
mod static_files;
mod stream;

pub use auth::Identity;
pub use config::{
    unknown_keys, view_names, AssistantConfig, Config, ConfigError, CountsConfig, FileTrust, ImportConfig, LayersConfig, LoadOptions,
    ViewsConfig, DEFAULT_LOGIN_HEADER, VIEW_NAMES,
};
pub use reload::Live;
pub use routes::{agent_router, browser_router, MAX_BODY_BYTES};
pub use error::ApiError;
pub use import_view::{PageView, PlanView};
pub use importer::{Importer, Limits as ImportLimits, PlanOut};
pub use inbox::FileKind;
pub use layers::{prerender_page, Prerendered};
/// Built-in filter renderings shared with the native app (same cache layout as the server).
pub mod image_layers {
    pub use crate::layers::{cache_usage, clear_cache, enforce_cache_limit, touch_rendering, CachedRendering};
    pub use crate::layers_builtin::{builtin_key, cached, render_builtin, LayerMeta, Rendering, BUILTIN_VERSION};
}
pub use routes_events::{DEFAULT_EVENTS_LIMIT, EVENT_FOCUS, MAX_EVENTS_LIMIT};
pub use routes_chat::{ChatHub, ChatUpdate, JobInfo};
pub use routes_library::{PageDetail, PageEntry};
pub use stream::{watch_log, KEEP_ALIVE, LAST_EVENT_ID, LOG_POLL};

use std::future::IntoFuture;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use ws_core::Event;
use ws_store::Store;

#[derive(Clone)]
pub struct AppState {
    pub store: Store,
    pub cfg: Arc<Config>,
    /// Every event a mutation writes is also sent here, for live streams.
    pub bus: broadcast::Sender<Event>,
    /// The assistant's queue and live answer stream.
    pub chat: Arc<ChatHub>,
    /// Image-layer render jobs.
    pub(crate) layers: Arc<layers::LayersHub>,
    /// Built symbol lists per manuscript (see `routes_symbols::list`).
    pub(crate) symbols_cache: Arc<routes_symbols::ListCache>,
    /// Tile pyramids (shared with the native app through the same directories).
    pub tiles: ws_tiles::TileCache,
    /// Merged overlay layers in binary form, cached on disk by record versions.
    pub overlays: ws_overlay::OverlayCache,
    /// Previews, uploads, jobs and discovery for adding manuscripts and texts.
    pub importer: Arc<Importer>,
    /// The parts of the config re-read on SIGHUP (see [`reload`]).
    pub(crate) live: Arc<RwLock<Live>>,
    /// The config file loaded, when known: add-on approvals live beside it.
    pub(crate) config_path: Option<Arc<PathBuf>>,
    /// Font checks, each in a separate worker process with hard limits (see [`fontguard`]).
    pub fonts: Arc<fontguard::FontChecker>,
    /// How many font checks may run at once.
    pub(crate) font_slots: Arc<tokio::sync::Semaphore>,
}

/// Font checks that may run at once on the server (each in its own worker process).
pub const FONT_CHECKS_AT_ONCE: usize = 2;

impl AppState {
    pub fn new(store: Store, cfg: Config, bus: broadcast::Sender<Event>) -> AppState {
        let layers = Arc::new(layers::LayersHub::new(cfg.layers_effective().map_or(1, |l| l.max_concurrent)));
        let (cfg_library, cfg_layers, cfg_overlays) = (cfg.library_dir.clone(), cfg.layers_cache_dir(), cfg.cache_dir().join("overlays"));
        let tiles = ws_tiles::TileCache::new(&cfg_library, cfg_layers, ws_tiles::DEFAULT_MEMORY_BUDGET);
        let importer = Arc::new(build_importer(&store, &cfg, &tiles, &bus));
        let fonts = Arc::new(fontguard::FontChecker::core().with_cache_dir(cfg.cache_dir().join("font-verdicts")));
        AppState {
            store,
            bus,
            chat: Arc::new(ChatHub::default()),
            layers,
            symbols_cache: Arc::default(),
            tiles,
            overlays: ws_overlay::OverlayCache::new(cfg_overlays),
            importer,
            live: Arc::new(RwLock::new(Live::from_config(&cfg))),
            cfg: Arc::new(cfg),
            config_path: None,
            fonts,
            font_slots: Arc::new(tokio::sync::Semaphore::new(FONT_CHECKS_AT_ONCE)),
        }
    }

    /// Use another font checker (tests point it at the `ws-font-worker` program).
    pub fn with_font_checker(mut self, checker: fontguard::FontChecker) -> AppState {
        self.fonts = Arc::new(checker);
        self
    }

    /// Name the config file the state was loaded from (for add-on approvals and SIGHUP reload).
    pub fn with_config_path(mut self, path: PathBuf) -> AppState {
        self.config_path = Some(Arc::new(path));
        self
    }

    /// The reloadable parts of the config as they are now.
    pub fn live(&self) -> Live {
        self.live.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The image-layer settings in force ([`Config::layers_effective`]) with the current
    /// pre-render list (which SIGHUP may have changed).
    pub(crate) fn layers_cfg(&self) -> Option<LayersConfig> {
        let mut l = self.cfg.layers_effective()?;
        l.prerender = self.live().prerender;
        Some(l)
    }
}

fn build_importer(store: &Store, cfg: &Config, tiles: &ws_tiles::TileCache, bus: &broadcast::Sender<Event>) -> Importer {
    let mut ctx = ws_import::ImportCtx::new(store.clone(), cfg.library_dir.clone(), tiles.clone(), ws_library::net_policy::NetPolicy::default());
    ctx.iiif_max_px = cfg.import.iiif_max_px;
    ctx.pdf_limits = cfg.import.pdf_limits();
    if !cfg.import.pdf_renderer.is_empty() {
        let timeout = std::time::Duration::from_secs(cfg.import.pdf_renderer_timeout_s);
        ctx.pdf_renderer = Some(ws_import::PdfRenderer { argv: cfg.import.pdf_renderer.clone(), timeout });
    }
    let discover = ws_discover::Discover::new(&cfg.discover);
    Importer::new(ctx, discover, cfg.data_dir.join("inbox"), ImportLimits::from_config(&cfg.import), bus.clone())
}

/// Serve the two routers on already-bound listeners until one of them
/// fails, and watch the log for events other processes write.
pub async fn serve_on(state: AppState, browser: TcpListener, agent: TcpListener) -> std::io::Result<()> {
    serve_listeners(state, browser, Some(agent)).await
}

/// [`serve_on`] with the agent listener optional (`None` when `agent_api` is off).
pub async fn serve_listeners(state: AppState, browser: TcpListener, agent: Option<TcpListener>) -> std::io::Result<()> {
    let browser = axum::serve(browser, browser_router(state.clone()));
    let agent_router = agent_router(state.clone());
    let agent = async move {
        match agent {
            Some(l) => axum::serve(l, agent_router).await,
            None => std::future::pending().await,
        }
    };
    // Never finishes; it stops when the listeners do.
    let log_watch = async {
        watch_log(state).await;
        Ok(())
    };
    tokio::try_join!(browser.into_future(), agent, log_watch)?;
    Ok(())
}

/// Bind `browser_bind` (and `agent_bind` when `agent_api` is on) from the config and serve.
pub async fn serve(state: AppState) -> std::io::Result<()> {
    let cfg = state.cfg.clone();
    let browser = TcpListener::bind(cfg.browser_bind).await?;
    let agent = if cfg.agent_api { Some(TcpListener::bind(cfg.agent_bind).await?) } else { None };
    let mode = cfg.mode_name();
    match &agent {
        Some(_) => tracing::info!(browser = %cfg.browser_bind, agent = %cfg.agent_bind, mode, "listening"),
        None => tracing::info!(browser = %cfg.browser_bind, mode, "listening (agent API off)"),
    }
    for line in startup_notes(&cfg) {
        eprintln!("ws: {line}");
    }
    serve_listeners(state, browser, agent).await
}

/// What `ws serve` tells the person who started it: where to point a browser, and whether the
/// web app was found.
pub fn startup_notes(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    if cfg.local_mode {
        out.push(format!("local mode: open http://{} in a browser on this machine", cfg.browser_bind));
    } else {
        out.push(format!(
            "proxy mode: browser listener on {} for an authenticating proxy (identity header {:?})",
            cfg.browser_bind,
            cfg.login_header()
        ));
    }
    if !cfg.web_dist.join("index.html").is_file() {
        out.push(format!(
            "no built web app at {} (run `npm ci && npm run build` in web/, or set web_dist; `ws paths` lists where it is looked for)",
            cfg.web_dist.display()
        ));
    }
    out.push(if cfg.agent_api { format!("agent API on {}", cfg.agent_bind) } else { "agent API off (agent_api = false)".to_string() });
    out
}

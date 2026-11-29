//! HTTP API for the manuscript workshop.
//!
//! Two routers with the same API, one per listener, differing only in how
//! the caller is identified (see [`auth`]) and in that the browser router
//! also serves the web app.
pub mod auth;
mod config;
pub mod paths;
mod csv;
mod routes_counts;
mod error;
mod layers;
mod routes_annotations;
mod assistant_sources;
mod routes_chat;
mod routes_events;
mod routes_explore;
mod routes_kb;
mod routes_library;
mod routes_research;
mod routes_items;
mod routes_symbols;
mod routes_trace;
mod routes_overlays;
mod routes_tiles;
mod static_files;
mod stream;

pub use auth::Identity;
pub use config::{unknown_keys, FileTrust, LoadOptions, AssistantConfig, Config, ConfigError, CountsConfig, KbConfig, LayersConfig};
pub use error::ApiError;
pub use layers::{prerender_page, Prerendered};
pub use routes_events::{DEFAULT_EVENTS_LIMIT, EVENT_FOCUS, MAX_EVENTS_LIMIT};
pub use routes_chat::{ChatHub, ChatUpdate, JobInfo};
pub use routes_library::PageDetail;
pub use stream::{watch_log, KEEP_ALIVE, LAST_EVENT_ID, LOG_POLL};

use auth::Listener;
use axum::extract::DefaultBodyLimit;
use axum::routing::{any, get, patch, post, put};
use axum::{middleware, Router};
use std::future::IntoFuture;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tower_http::trace::TraceLayer;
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
    /// Limits concurrent knowledge-base processes.
    pub kb_slots: Arc<tokio::sync::Semaphore>,
    /// Built symbol lists per manuscript (see `routes_symbols::list`).
    pub(crate) symbols_cache: Arc<routes_symbols::ListCache>,
    /// Tile pyramids (shared with the native app through the same directories).
    pub tiles: ws_tiles::TileCache,
    /// Merged overlay layers in binary form, cached on disk by record versions.
    pub overlays: ws_overlay::OverlayCache,
}

impl AppState {
    pub fn new(store: Store, cfg: Config, bus: broadcast::Sender<Event>) -> AppState {
        let layers = Arc::new(layers::LayersHub::new(cfg.layers.as_ref().map_or(1, |l| l.max_concurrent)));
        let (cfg_library, cfg_layers, cfg_overlays) = (cfg.library_dir.clone(), cfg.layers_cache_dir(), cfg.cache_dir().join("overlays"));
        AppState {
            store,
            cfg: Arc::new(cfg),
            bus,
            chat: Arc::new(ChatHub::default()),
            layers,
            kb_slots: Arc::new(tokio::sync::Semaphore::new(routes_kb::MAX_PARALLEL)),
            symbols_cache: Arc::default(),
            tiles: ws_tiles::TileCache::new(&cfg_library, cfg_layers, ws_tiles::DEFAULT_MEMORY_BUDGET),
            overlays: ws_overlay::OverlayCache::new(cfg_overlays),
        }
    }
}

/// Routes that are identical on both listeners.
fn api_routes() -> Router<AppState> {
    Router::new()
        .route("/api/manuscripts", get(routes_library::list_manuscripts))
        .route("/api/manuscripts/{m}/pages", get(routes_library::list_pages))
        .route("/api/manuscripts/{m}/pages/{p}", get(routes_library::get_page))
        .route(
            "/api/manuscripts/{m}/pages/{p}/annotations",
            get(routes_annotations::list).post(routes_annotations::create),
        )
        .route(
            "/api/manuscripts/{m}/pages/{p}/counts",
            get(routes_counts::get_page).put(routes_counts::put_page),
        )
        .route("/api/manuscripts/{m}/counts/export", get(routes_counts::export))
        .route("/api/manuscripts/{m}/pages/{p}/counts/history", get(routes_counts::history))
        .route("/api/manuscripts/{m}/count-fields", get(routes_counts::list_fields))
        .route("/api/manuscripts/{m}/count-fields/{id}", put(routes_counts::put_field))
        .route("/api/manuscripts/{m}/findings", get(routes_research::list_findings))
        .route(
            "/api/manuscripts/{m}/findings/{key}",
            put(routes_research::put_finding).delete(routes_research::delete_finding),
        )
        .route("/api/manuscripts/{m}/findings/{key}/history", get(routes_research::finding_history))
        .route("/api/manuscripts/{m}/tests", get(routes_research::list_tests))
        .route(
            "/api/manuscripts/{m}/tests/{key}",
            get(routes_research::get_test).put(routes_research::put_test).delete(routes_research::delete_test),
        )
        .route("/api/manuscripts/{m}/tests/{key}/results", put(routes_research::put_test_result))
        .route("/api/manuscripts/{m}/pages/{p}/tests", get(routes_research::page_tests))
        .route("/api/manuscripts/{m}/pages/{p}/text", get(routes_research::page_text))
        .route("/api/manuscripts/{m}/text/summary", get(routes_research::text_summary))
        .route("/api/manuscripts/{m}/presets", get(routes_research::get_presets).put(routes_research::put_presets))
        .route("/api/manuscripts/{m}/notes/export", get(routes_research::export_notes))
        .route("/api/manuscripts/{m}/symbols", get(routes_symbols::list))
        .route("/api/manuscripts/{m}/symbols/{set}", put(routes_symbols::put_set))
        .route(
            "/api/manuscripts/{m}/symbols/{set}/{id}",
            put(routes_symbols::put_symbol).delete(routes_symbols::delete_symbol),
        )
        .route("/api/manuscripts/{m}/compositions", get(routes_symbols::list_compositions))
        .route("/api/manuscripts/{m}/compositions/{key}", put(routes_symbols::put_composition))
        .route("/api/manuscripts/{m}/items", get(routes_items::list_items))
        .route(
            "/api/manuscripts/{m}/items/{key}",
            get(routes_items::get_item)
                .put(routes_items::put_item)
                .delete(routes_items::delete_item)
                .layer(routes_items::item_body_limit()),
        )
        .route("/api/manuscripts/{m}/links", get(routes_items::list_links))
        .route(
            "/api/manuscripts/{m}/links/{key}",
            put(routes_items::put_link).delete(routes_items::delete_link),
        )
        .route("/api/manuscripts/{m}/equations", get(routes_symbols::list_equations))
        .route("/api/manuscripts/{m}/equations/{key}", put(routes_symbols::put_equation))
        .route("/api/manuscripts/{m}/pages/{p}/text/{layer}", put(routes_research::put_page_text).layer(DefaultBodyLimit::max(routes_research::MAX_TEXT_BYTES)))
        .route("/api/manuscripts/{m}/pages/{p}/layers", get(layers::get_layers))
        .route("/api/manuscripts/{m}/pages/{p}/overlays", get(routes_overlays::page_overlays))
        .route("/api/manuscripts/{m}/pages/{p}/overlays/{layer}/bin", get(routes_overlays::get_page_overlay_bin))
        .route("/api/manuscripts/{m}/pages/{p}/overlays/{layer}/extra", get(routes_overlays::get_page_overlay_extra))
        .route(
            "/api/manuscripts/{m}/pages/{p}/overlays/{layer}",
            get(routes_overlays::get_page_overlay)
                .put(routes_research::put_page_overlay)
                .delete(routes_research::delete_page_overlay)
                .layer(DefaultBodyLimit::max(routes_research::MAX_OVERLAY_BYTES)),
        )
        .route(
            "/api/manuscripts/{m}/font",
            get(routes_research::get_font)
                .put(routes_research::put_font)
                .layer(DefaultBodyLimit::max(routes_research::MAX_FONT_BYTES)),
        )
        .route("/api/manuscripts/{m}/font/info", get(routes_research::font_info))
        .route("/api/manuscripts/{m}/font/variants", get(routes_research::font_variants))
        .route(
            "/api/manuscripts/{m}/explore/trace-sets",
            post(routes_trace::post_set).layer(DefaultBodyLimit::max(routes_trace::MAX_SET_BYTES)),
        )
        .route(
            "/api/manuscripts/{m}/explore/trace-submissions",
            get(routes_trace::list_submissions).post(routes_trace::post_submission).layer(DefaultBodyLimit::max(routes_trace::MAX_SUBMISSION_BYTES)),
        )
        .route("/api/manuscripts/{m}/explore/trace-export", get(routes_trace::export))
        .route("/api/manuscripts/{m}/overlay-corrections", get(routes_trace::corrections))
        .route("/api/manuscripts/{m}/explore/{kind}", get(routes_explore::list))
        .route(
            "/api/manuscripts/{m}/explore/{kind}/{key}",
            put(routes_explore::put).delete(routes_explore::delete),
        )
        .route("/api/kb/status", get(routes_kb::status))
        .route("/api/kb/search", get(routes_kb::search))
        .route("/api/kb/known", get(routes_kb::known))
        .route("/api/kb/get", get(routes_kb::get))
        .route("/api/kb/idea", post(routes_kb::idea))
        .route("/api/annotations/{id}", patch(routes_annotations::update))
        .route("/api/me", get(me))
        .route("/api/events", get(routes_events::list))
        .route("/api/stream", get(stream::stream))
        .route("/api/focus", post(routes_events::focus))
        .route("/api/{*rest}", any(error::unknown_route))
        .route("/iiif/{m}/{p}/{*path}", get(static_files::tile))
        .route("/iiif-layers/{m}/{p}/{key}/{layer}/{*path}", get(layers::tile))
        .route("/tiles/{m}/{p}/{version}/{*path}", get(routes_tiles::tile))
}

/// `GET /api/me`: who the caller is, as written on their notes.
async fn me(auth::Identity(author): auth::Identity) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({ "author": author }))
}

/// Largest request body read. Annotations are short text; nothing here
/// takes an upload.
pub const MAX_BODY_BYTES: usize = 256 * 1024;

/// Authentication wraps everything in the router, fallback included.
fn guarded(router: Router<AppState>, state: AppState, listener: Listener) -> Router {
    router
        .fallback(error::unknown_route)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        // gzip (fastest level: about 4x on overlay JSON at little CPU) for clients that ask; images and
        // event streams are left alone.
        .layer(tower_http::compression::CompressionLayer::new().quality(tower_http::CompressionLevel::Fastest))
        .layer(middleware::from_fn_with_state((state.clone(), listener), auth::authenticate))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// For the browser listener: identity from local mode or the proxy login
/// header (see [`auth`]); also serves the web app at `/`.
pub fn browser_router(state: AppState) -> Router {
    let web_app = api_routes()
        .route("/api/chat", get(routes_chat::conversations))
        .route("/api/chat/sources", get(routes_chat::sources))
        .route("/api/chat/status", get(routes_chat::status))
        .route("/api/chat/stream", get(routes_chat::stream))
        .route("/api/chat/{id}", get(routes_chat::messages))
        .route("/api/chat/{id}/messages", post(routes_chat::send))
        .route("/", get(static_files::web_index))
        .route("/{*path}", get(static_files::web_file));
    guarded(web_app, state, Listener::Browser)
}

/// For the loopback agent listener: identity from a bearer token.
pub fn agent_router(state: AppState) -> Router {
    guarded(api_routes(), state, Listener::Agent)
}

/// Serve the routers on already-bound listeners until one of them fails, and
/// watch the log for events other processes write. `agent` is `None` when the
/// agent API is off.
pub async fn serve_on(state: AppState, browser: TcpListener, agent: Option<TcpListener>) -> std::io::Result<()> {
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
    let browser = TcpListener::bind(state.cfg.browser_bind).await?;
    let agent = if state.cfg.agent_api { Some(TcpListener::bind(state.cfg.agent_bind).await?) } else { None };
    let mode = if state.cfg.local_mode { "local" } else { "proxy" };
    match &agent {
        Some(_) => tracing::info!(browser = %state.cfg.browser_bind, agent = %state.cfg.agent_bind, mode, "listening"),
        None => tracing::info!(browser = %state.cfg.browser_bind, mode, "listening (agent API off)"),
    }
    eprintln!("ws: open http://{} in a browser on this machine", state.cfg.browser_bind);
    serve_on(state, browser, agent).await
}

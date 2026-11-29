//! The route tables of the two listeners.
use crate::auth::{self, Listener};
use crate::*;
use axum::extract::DefaultBodyLimit;
use axum::routing::{any, get, patch, post, put};
use axum::{middleware, Router};
use tower_http::trace::TraceLayer;

/// Routes that are identical on both listeners.
fn api_routes() -> Router<AppState> {
    let router = Router::new()
        .route("/api/manuscripts", get(routes_library::list_manuscripts))
        .route("/api/manuscripts/{m}/pages", get(routes_library::list_pages))
        .route("/api/manuscripts/{m}/pages/{p}", get(routes_library::get_page))
        .route("/api/manuscripts/{m}/pages/{p}/bundle", get(routes_bundle::bundle))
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
        .route("/api/import/preview", post(routes_import::preview))
        .route("/api/import", post(routes_import::start))
        .route("/api/import/jobs", get(routes_import::jobs))
        .route("/api/import/jobs/{id}", get(routes_import::job))
        .route("/api/import/jobs/{id}/cancel", post(routes_import::cancel))
        .route("/api/import/catalogue/preview", post(routes_import::catalogue_preview))
        .route("/api/import/catalogue", post(routes_import::catalogue_import))
        .route("/api/discover", get(routes_import::discover))
        .route(
            "/api/manuscripts/{m}/texts/preview",
            post(routes_texts::preview).layer(DefaultBodyLimit::max(routes_texts::MAX_TEXT_BODY)),
        )
        .route("/api/manuscripts/{m}/texts", post(routes_texts::import))
        .route("/api/kb/status", get(routes_kb::status))
        .route("/api/kb/search", get(routes_kb::search))
        .route("/api/kb/known", get(routes_kb::known))
        .route("/api/kb/get", get(routes_kb::get))
        .route("/api/kb/idea", post(routes_kb::idea))
        .route("/api/annotations/{id}", patch(routes_annotations::update))
        .route("/api/me", get(me))
        .route("/api/features", get(routes_features::features))
        .route("/api/addons", get(routes_addons::list))
        .route("/api/events", get(routes_events::list))
        .route("/api/stream", get(stream::stream))
        .route("/api/focus", post(routes_events::focus))
        .route("/api/{*rest}", any(error::unknown_route))
        .route("/iiif/{m}/{p}/{*path}", get(static_files::tile))
        .route("/iiif-layers/{m}/{p}/{key}/{layer}/{*path}", get(layers::tile))
        .route("/tiles/{m}/{p}/{version}/{*path}", get(routes_tiles::tile));
    #[cfg(feature = "research-extras")]
    let router = router.merge(extras::api_routes());
    router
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
    let upload_limit = state.cfg.import.max_upload_mb as usize * (1 << 20) + routes_upload::FRAMING_SLACK;
    let web_app = api_routes()
        .route("/api/import/upload", post(routes_upload::upload).layer(DefaultBodyLimit::max(upload_limit)))
        .route("/api/manuscripts/{m}/remove-preview", get(routes_remove::remove_preview))
        .route("/api/manuscripts/{m}", axum::routing::delete(routes_remove::remove))
        .route("/api/chat", get(routes_chat::conversations))
        .route("/api/chat/sources", get(routes_chat::sources))
        .route("/api/chat/status", get(routes_chat::status))
        .route("/api/chat/stream", get(routes_chat::stream))
        .route("/api/chat/{id}", get(routes_chat::messages))
        .route("/api/chat/{id}/messages", post(routes_chat::send))
        .route("/", get(static_files::web_index))
        .route("/{*path}", get(static_files::web_file));
    #[cfg(feature = "research-extras")]
    let web_app = web_app.merge(extras::browser_routes());
    guarded(web_app, state, Listener::Browser)
}

/// For the loopback agent listener: identity from a bearer token.
pub fn agent_router(state: AppState) -> Router {
    guarded(api_routes(), state, Listener::Agent)
}

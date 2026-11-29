//! What the import UI runs on: the importer's contexts, built once from the config.
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use ws_api::Config;
use ws_core::Author;
use ws_discover::Discover;
use ws_import::{ImportCtx, PdfRenderer, PreviewCtx};
use ws_library::net_policy::NetPolicy;
use ws_store::Store;
use ws_tiles::TileCache;

/// Staging folders older than this are removed at start.
const INBOX_KEEP: Duration = Duration::from_secs(2 * 24 * 3600);

pub struct ImportEnv {
    pub ictx: ImportCtx,
    pub pctx: PreviewCtx,
    pub discover: Arc<Discover>,
    /// One small runtime for the async search; everything else uses plain threads.
    pub runtime: tokio::runtime::Runtime,
    /// Who the app writes as (`[native] author`).
    pub author: Author,
    /// Where dropped loose images are copied for a preview and import.
    pub inbox: PathBuf,
}

impl ImportEnv {
    pub fn new(cfg: &Config, store: Store, tiles: TileCache, author: Author) -> ImportEnv {
        let mut ictx = ImportCtx::new(store, cfg.library_dir.clone(), tiles, NetPolicy::default());
        ictx.iiif_max_px = cfg.import.iiif_max_px;
        ictx.pdf_limits = cfg.import.pdf_limits();
        if !cfg.import.pdf_renderer.is_empty() {
            ictx.pdf_renderer = Some(PdfRenderer { argv: cfg.import.pdf_renderer.clone(), timeout: Duration::from_secs(cfg.import.pdf_renderer_timeout_s) });
        }
        let pctx = ictx.preview_ctx();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("ws-discover")
            .enable_all()
            .build()
            .expect("tokio runtime for search");
        let inbox = cfg.cache_dir().join("import-drop");
        prune_inbox(&inbox);
        ImportEnv { ictx, pctx, discover: Arc::new(Discover::new(&cfg.discover)), runtime, author, inbox }
    }
}

/// Best effort: remove staging folders nobody can still be using.
fn prune_inbox(inbox: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(inbox) else { return };
    for e in entries.flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > INBOX_KEEP);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

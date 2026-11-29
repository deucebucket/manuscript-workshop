//! The importer for add-ons: [`AddonImporter`] gives `ws-addon`'s host
//! functions (`import.preview`, `import.start`, `discover.search`) the same
//! hub the HTTP routes use, so plans stay server-side and are owned by the
//! add-on that previewed them.
//!
//! The embedding app builds one and hands it over with
//! `AddonHost::set_importer(Arc::new(AddonImporter::new(state.importer.clone(), handle)))`,
//! `handle` being a handle to the tokio runtime that drives discovery.
use crate::importer::Importer;
use serde_json::{json, Value};
use std::sync::Arc;
use ws_addon::ImportHandle;
use ws_core::Author;
use ws_import::MetadataEdits;

pub struct AddonImporter {
    importer: Arc<Importer>,
    runtime: tokio::runtime::Handle,
}

impl AddonImporter {
    pub fn new(importer: Arc<Importer>, runtime: tokio::runtime::Handle) -> AddonImporter {
        AddonImporter { importer, runtime }
    }
}

impl ImportHandle for AddonImporter {
    fn preview(&self, owner: &str, input: &str) -> Result<Value, String> {
        let out = self.importer.preview(input, owner, false).map_err(|e| e.message())?;
        serde_json::to_value(out).map_err(|e| e.to_string())
    }

    fn start(&self, owner: &str, plan_id: &str, edits: Value, author: &Author, on_behalf: Option<&str>) -> Result<Value, String> {
        let edits: MetadataEdits = serde_json::from_value(edits).map_err(|e| format!("bad edits: {e}"))?;
        // The add-on's own identity and the person it acts for may see the job.
        let mut viewers = vec![crate::importer::owner_key(author)];
        viewers.extend(on_behalf.map(|u| format!("user:{u}")));
        let job = self.importer.start(plan_id, edits, owner, &viewers).map_err(|e| e.message())?;
        let note = json!({"job": job.id, "slug": job.slug, "title": job.title, "on_behalf_of": on_behalf});
        let _ = self.importer.ctx().store.append_event(author, "import.requested", note);
        Ok(json!({ "job": job }))
    }

    fn search(&self, query: &str, source: Option<&str>, page: u32) -> Result<Value, String> {
        // From a thread of its own, so this works from inside the runtime too.
        std::thread::scope(|s| {
            s.spawn(|| self.runtime.block_on(self.importer.search(query, source, page)))
                .join()
                .map_err(|_| "search failed".to_string())?
                .map_err(|e| e.message())
        })
    }
}

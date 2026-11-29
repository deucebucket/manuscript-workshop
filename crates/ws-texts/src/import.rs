//! Write aligned text layers to the store, one record per page.
use crate::{Result, TextError};
use serde::Serialize;
use ws_core::{valid_key, TextLayer, COLLECTION_TEXT};
use ws_core::Author;
use ws_store::{RecordWrite, Store};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct ImportCounts {
    pub written: usize,
    /// Pages whose stored layer was already identical (nothing written).
    pub unchanged: usize,
}

/// Write each `(page id, layer)` as the text layer `layer_name` of that page, the way the HTTP API
/// does. Identical content is not rewritten, so running the same import again changes nothing.
/// Everything is validated before the first write.
pub fn import(store: &Store, manuscript: &str, layer_name: &str, layers: &[(String, TextLayer)], author: &Author) -> Result<ImportCounts> {
    if !valid_key(layer_name) || layer_name.contains('@') {
        return Err(TextError::Invalid("layer name must be 1-128 of A-Z a-z 0-9 . _ : -".into()));
    }
    let known: Vec<String> = store.list_pages(manuscript)?.into_iter().map(|p| p.page).collect();
    for (page, layer) in layers {
        if !known.contains(page) {
            return Err(TextError::Invalid(format!("page {page} is not in manuscript {manuscript}")));
        }
        layer.validate().map_err(|e| TextError::Invalid(format!("page {page}: {e}")))?;
    }
    let mut counts = ImportCounts::default();
    for (page, layer) in layers {
        let body = serde_json::to_value(layer).map_err(|e| TextError::Invalid(e.to_string()))?;
        let key = TextLayer::key(layer_name, page);
        let w = RecordWrite { collection: COLLECTION_TEXT, manuscript, key: &key, page: Some(page), body };
        let (_, event) = store.put_record(&w, author)?;
        if event.is_some() {
            counts.written += 1;
        } else {
            counts.unchanged += 1;
        }
    }
    Ok(counts)
}

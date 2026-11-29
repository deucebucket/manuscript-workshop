//! Is this already in the library?
use crate::error::Result;
use crate::plan::Metadata;
use std::collections::BTreeSet;
use std::path::Path;
use ws_core::Source;
use ws_library::provenance::{Layout, Provenance};
use ws_store::Store;

fn ids_of(m: &Metadata) -> BTreeSet<&str> {
    [m.manifest_id.as_deref(), m.source_url.as_deref()].into_iter().flatten().filter(|s| !s.is_empty()).collect()
}

/// The slug of a manuscript that has the same IIIF manifest id (or URL) as
/// `metadata`, or the same set of image hashes as `hashes` (when given).
/// With `deep` false only what the store itself knows is compared (fast
/// for thousands of checks); with `deep` true each manuscript's saved
/// provenance is read too.
pub fn find_duplicate(
    store: &Store,
    library_dir: &Path,
    metadata: &Metadata,
    hashes: &[String],
    deep: bool,
) -> Result<Option<String>> {
    let wanted = ids_of(metadata);
    let wanted_hashes: BTreeSet<&str> = hashes.iter().map(String::as_str).collect();
    for m in store.list_manuscripts()? {
        if !wanted.is_empty() {
            if let Source::Iiif { manifest_url } = &m.source {
                if wanted.contains(manifest_url.as_str()) {
                    return Ok(Some(m.slug));
                }
            }
            if deep {
                if let Ok(layout) = Layout::new(library_dir, &m.slug) {
                    if let Ok(Some(prov)) = Provenance::load(&layout.manuscript_dir) {
                        if let Some(pm) = &prov.metadata {
                            if ids_of(pm).iter().any(|i| wanted.contains(i)) {
                                return Ok(Some(m.slug));
                            }
                        }
                    }
                }
            }
        }
        if !wanted_hashes.is_empty() {
            let have: BTreeSet<String> = store.list_pages(&m.slug)?.into_iter().map(|p| p.image.sha256).collect();
            if have.iter().map(String::as_str).collect::<BTreeSet<_>>() == wanted_hashes {
                return Ok(Some(m.slug));
            }
        }
    }
    Ok(None)
}

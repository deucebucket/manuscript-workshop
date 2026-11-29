//! Merged layers as WSOV files on disk, named by the versions of the records they were built
//! from, so the server and the native app share them and an agent's PUT can never be missed.
use crate::wsov::{decode, encode, merge, OverlayGeom};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ws_core::{OverlayLayer, COLLECTION_OVERLAY};
use ws_store::Store;

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("store: {0}")]
    Store(#[from] ws_store::StoreError),
    #[error("{0}")]
    Bad(String),
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
}

/// A layer's binary form and its content tag (also the HTTP ETag).
#[derive(Debug, Clone)]
pub struct Loaded {
    pub tag: String,
    pub bytes: Arc<Vec<u8>>,
}

/// One overlay layer of a page as the page lists it (parts folded into their base layer).
#[derive(Debug, Clone, PartialEq)]
pub struct LayerParts {
    pub layer: String,
    /// Record layer names with versions, base first, then `.part2`, `.part3`, ... in number order.
    pub parts: Vec<(String, i64)>,
}

/// `inktrace.part3` -> (`inktrace`, 3); a plain name -> (name, 1).
pub fn split_part(name: &str) -> (&str, u32) {
    if let Some((base, n)) = name.rsplit_once(".part") {
        if let Ok(n) = n.parse::<u32>() {
            if n >= 2 && !base.is_empty() {
                return (base, n);
            }
        }
    }
    (name, 1)
}

/// Group a page's overlay records into layers. A part without its base record stands alone,
/// as in the web viewer.
pub fn group_parts(records: &[(String, i64)]) -> Vec<LayerParts> {
    let bases: std::collections::BTreeSet<&str> = records.iter().filter(|(n, _)| split_part(n).1 == 1).map(|(n, _)| n.as_str()).collect();
    let mut out: Vec<LayerParts> = Vec::new();
    for (name, v) in records {
        let (base, n) = split_part(name);
        if n == 1 || !bases.contains(base) {
            out.push(LayerParts { layer: name.clone(), parts: vec![(name.clone(), *v)] });
        }
    }
    for (name, v) in records {
        let (base, n) = split_part(name);
        if n > 1 && bases.contains(base) {
            if let Some(l) = out.iter_mut().find(|l| l.layer == base) {
                l.parts.push((name.clone(), *v));
            }
        }
    }
    for l in &mut out {
        l.parts.sort_by_key(|(n, _)| split_part(n).1);
    }
    out
}

/// The content tag of a set of parts.
pub fn tag_of(parts: &[(String, i64)]) -> String {
    let mut h = Sha256::new();
    h.update(format!("wsov{}|", crate::wsov::FORMAT_VERSION));
    for (n, v) in parts {
        h.update(format!("{n}:{v}|"));
    }
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn plain(s: &str) -> bool {
    !s.is_empty() && s.len() <= 200 && !s.starts_with('.') && !s.contains(['/', '\\', '\0'])
}

#[derive(Clone)]
pub struct OverlayCache {
    dir: PathBuf,
}

impl OverlayCache {
    /// `dir` is the cache root (e.g. `<data_dir>/cache/overlays`).
    pub fn new(dir: impl Into<PathBuf>) -> OverlayCache {
        OverlayCache { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The overlay layers of a page with their record versions (bodies are not read).
    pub fn page_layers(store: &Store, manuscript: &str, page: &str) -> Result<Vec<LayerParts>, CacheError> {
        let suffix = format!("@{page}");
        let metas = store.list_page_record_meta(COLLECTION_OVERLAY, manuscript, page, &[], &[])?;
        let records: Vec<(String, i64)> = metas.into_iter().filter_map(|m| m.key.strip_suffix(&suffix).map(|l| (l.to_string(), m.version))).collect();
        Ok(group_parts(&records))
    }

    /// The merged layer `layer` of a page in WSOV form, built and stored on first use.
    /// `None` when the page has no such layer.
    pub fn load(&self, store: &Store, manuscript: &str, page: &str, layer: &str) -> Result<Option<Loaded>, CacheError> {
        if ![manuscript, page, layer].iter().all(|s| plain(s)) {
            return Err(CacheError::Bad("not a plain name".into()));
        }
        let Some(lp) = Self::page_layers(store, manuscript, page)?.into_iter().find(|l| l.layer == layer) else {
            return Ok(None);
        };
        let tag = tag_of(&lp.parts);
        let page_dir = self.dir.join(manuscript).join(page);
        let file = page_dir.join(format!("{layer}-{tag}.wsov"));
        if let Ok(bytes) = std::fs::read(&file) {
            if decode(&bytes).is_ok() {
                return Ok(Some(Loaded { tag, bytes: Arc::new(bytes) }));
            }
        }
        let mut parts = Vec::new();
        for (name, _) in &lp.parts {
            let key = OverlayLayer::key(name, page);
            let Some(rec) = store.get_record(COLLECTION_OVERLAY, manuscript, &key)? else { continue };
            let layer: OverlayLayer = serde_json::from_value(rec.body).map_err(|e| CacheError::Bad(format!("{name}: {e}")))?;
            parts.push((name.clone(), layer, rec.version));
        }
        // A write between listing and reading changes a version: tag what was actually read.
        let read: Vec<(String, i64)> = parts.iter().map(|(n, _, v)| (n.clone(), *v)).collect();
        let tag = tag_of(&read);
        let Some(geom) = merge(&parts) else { return Ok(None) };
        let bytes = encode(&geom);
        if let Err(e) = write_atomic(&page_dir, &format!("{layer}-{tag}.wsov"), &bytes) {
            // The cache is an optimisation: serve the bytes anyway.
            eprintln!("ws-overlay: cannot cache {manuscript}/{page}/{layer}: {e}");
        } else {
            sweep(&page_dir, layer, &tag);
        }
        Ok(Some(Loaded { tag, bytes: Arc::new(bytes) }))
    }

    /// [`Self::load`] decoded.
    pub fn geometry(&self, store: &Store, manuscript: &str, page: &str, layer: &str) -> Result<Option<(String, OverlayGeom)>, CacheError> {
        match self.load(store, manuscript, page, layer)? {
            None => Ok(None),
            Some(l) => Ok(Some((l.tag, decode(&l.bytes).map_err(|e| CacheError::Bad(e.to_string()))?))),
        }
    }
}

fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), CacheError> {
    std::fs::create_dir_all(dir).map_err(|e| CacheError::Io(dir.to_path_buf(), e))?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = dir.join(format!(".{name}.{}.{nanos}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| CacheError::Io(tmp.clone(), e))?;
    std::fs::rename(&tmp, dir.join(name)).map_err(|e| CacheError::Io(tmp, e))
}

/// Remove older builds of the same layer.
fn sweep(dir: &Path, layer: &str, keep_tag: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let prefix = format!("{layer}-");
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".wsov")) {
            if rest != keep_tag && rest.len() == 16 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_group_like_the_web() {
        let r = |v: &[(&str, i64)]| v.iter().map(|(n, x)| (n.to_string(), *x)).collect::<Vec<_>>();
        let g = group_parts(&r(&[("ink.part3", 4), ("ink", 1), ("ink.part2", 2), ("objects", 7), ("lone.part2", 1)]));
        assert_eq!(g.len(), 3);
        let ink = g.iter().find(|l| l.layer == "ink").unwrap();
        assert_eq!(ink.parts, r(&[("ink", 1), ("ink.part2", 2), ("ink.part3", 4)]));
        assert!(g.iter().any(|l| l.layer == "lone.part2"));
        assert_eq!(split_part("a.part10"), ("a", 10));
        assert_eq!(split_part("a.part1"), ("a.part1", 1));
        assert_eq!(split_part("a.partx"), ("a.partx", 1));
        assert_ne!(tag_of(&r(&[("ink", 1)])), tag_of(&r(&[("ink", 2)])));
        assert_eq!(tag_of(&r(&[("ink", 1)])).len(), 16);
    }
}

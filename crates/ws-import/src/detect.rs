//! Telling what an input is.
use crate::error::{io_err, ImportError, Result};
use crate::plan::SourceKind;
use serde_json::Value;
use std::io::Read;
use std::path::Path;

/// Largest local JSON file read to classify it.
const MAX_JSON: u64 = 64 << 20;

pub(crate) fn is_url(s: &str) -> bool {
    let l = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}

/// IIIF Presentation resource kind from its `type` / `@type`.
pub(crate) fn json_kind(v: &Value) -> Option<SourceKind> {
    let ty = v.get("type").or_else(|| v.get("@type")).and_then(Value::as_str).unwrap_or("");
    if ty.contains("Collection") {
        Some(SourceKind::IiifCollection)
    } else if ty.contains("Manifest") || v.get("sequences").is_some() {
        Some(SourceKind::IiifManifest)
    } else if v.get("manifests").is_some() || v.get("collections").is_some() {
        Some(SourceKind::IiifCollection)
    } else {
        None
    }
}

/// A guess from the URL alone; `preview` fetches and settles it.
pub(crate) fn detect_url(input: &str) -> SourceKind {
    let Ok(url) = reqwest::Url::parse(input) else { return SourceKind::WebPage };
    let path = url.path().to_ascii_lowercase();
    let query_manifest = url.query_pairs().any(|(k, _)| k == "manifest" || k == "iiif-content");
    let last = path.rsplit('/').next().unwrap_or("");
    if query_manifest || matches!(last, "manifest" | "manifest.json" | "manifest.jsonld") {
        SourceKind::IiifManifest
    } else if path.contains("collection") && (last.ends_with(".json") || path.contains("iiif")) {
        SourceKind::IiifCollection
    } else {
        SourceKind::WebPage
    }
}

fn detect_file(path: &Path) -> Result<SourceKind> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "zip" => return Ok(SourceKind::Zip),
        "pdf" => return Ok(SourceKind::Pdf),
        "csv" | "tsv" | "tab" => return Ok(SourceKind::Catalogue),
        // One image: a manuscript of one page (planned like a folder of one).
        "jpg" | "jpeg" | "png" | "tif" | "tiff" => return Ok(SourceKind::Folder),
        _ => {}
    }
    let mut head = Vec::new();
    std::fs::File::open(path).map_err(io_err(path))?.take(MAX_JSON + 1).read_to_end(&mut head).map_err(io_err(path))?;
    if head.starts_with(b"%PDF-") {
        return Ok(SourceKind::Pdf);
    }
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) || head.starts_with(b"\x89PNG") || head.starts_with(b"II*\0") || head.starts_with(b"MM\0*") {
        return Ok(SourceKind::Folder);
    }
    if head.starts_with(b"PK\x03\x04") {
        return Ok(SourceKind::Zip);
    }
    let first = head.iter().find(|b| !b.is_ascii_whitespace()).copied();
    if first == Some(b'{') && head.len() as u64 <= MAX_JSON {
        let v: Value = serde_json::from_slice(&head)
            .map_err(|e| ImportError::Unsupported(format!("{}: not valid JSON ({e})", path.display())))?;
        return json_kind(&v).ok_or_else(|| {
            ImportError::Unsupported(format!("{}: JSON, but not an IIIF manifest or collection", path.display()))
        });
    }
    Err(ImportError::Unsupported(format!(
        "{}: not a folder or image file, zip, PDF, IIIF manifest or collection, or CSV/TSV catalogue",
        path.display()
    )))
}

/// What `input` is: a folder, a file (zip, PDF, IIIF JSON, CSV/TSV) or a URL.
///
/// A URL is classified by its shape only (a manifest or collection looks
/// like one, anything else is a [`SourceKind::WebPage`]); `preview`
/// fetches it and reports the real kind in the plan.
pub fn detect(input: &str) -> Result<SourceKind> {
    let input = input.trim();
    if input.is_empty() {
        return Err(ImportError::Unsupported("nothing to import: the input is empty".into()));
    }
    if is_url(input) {
        return Ok(detect_url(input));
    }
    let path = Path::new(input);
    let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ImportError::NotFound(input.to_string()),
        _ => io_err(path)(e),
    })?;
    if meta.is_dir() {
        Ok(SourceKind::Folder)
    } else {
        detect_file(path)
    }
}

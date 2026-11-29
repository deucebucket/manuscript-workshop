//! Font packs: the fonts a manuscript's text layers are drawn in (any TTF, OTF, WOFF or WOFF2 of
//! the manuscript's script), one default and any number of named variants (record keys `font`
//! and `font.<variant>` in the `font` collection; files under the library as `<sha256>.<ext>`).
//! The HTTP routes (`/api/manuscripts/{m}/font...`) and the native app share this code.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use ws_core::Author;
use ws_store::{RecordWrite, Store};

pub const COLLECTION_FONT: &str = "font";
pub const MAX_FONT_BYTES: usize = 4 * 1024 * 1024;

/// Where a manuscript's font files are.
pub fn font_dir(library_dir: &Path, m: &str) -> PathBuf {
    library_dir.join("manuscripts").join(m).join("font")
}

/// The font format by its magic bytes: (extension, media type). Only the magic: use
/// [`crate::fontcheck::check`] before storing or loading a font.
pub fn sniff(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    crate::fontcheck::Kind::sniff(bytes).map(|k| (k.ext(), k.media_type()))
}

/// The record key of a variant (`default` or empty: the default font), or `None` when the name
/// is not 1-40 of A-Z a-z 0-9 _ -.
pub fn variant_key(variant: &str) -> Option<String> {
    match variant {
        "" | "default" => Some("font".into()),
        v if (1..=40).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) => Some(format!("font.{v}")),
        _ => None,
    }
}

/// One font of a manuscript as the record holds it.
#[derive(Debug, Clone, PartialEq)]
pub struct FontEntry {
    /// `default` or the variant name.
    pub variant: String,
    pub label: Option<String>,
    pub family: Option<String>,
    pub file: String,
    pub media_type: String,
    pub sha256: String,
}

impl FontEntry {
    fn from_record(key: &str, b: &Value) -> Option<FontEntry> {
        let variant = if key == "font" { "default".to_string() } else { key.strip_prefix("font.")?.to_string() };
        let s = |k: &str| b[k].as_str().map(str::to_string).filter(|v| !v.is_empty());
        let file = s("file")?;
        // the file name is <sha>.<ext> as written below; anything else is a corrupt record
        if !file.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.') || file.starts_with('.') {
            return None;
        }
        Some(FontEntry { variant, label: s("label"), family: s("family"), file, media_type: s("media_type").unwrap_or_default(), sha256: s("sha256").unwrap_or_default() })
    }

    /// The name people see: the label, else the family, else the variant.
    pub fn name(&self) -> String {
        self.label.clone().or_else(|| self.family.clone()).unwrap_or_else(|| if self.variant == "default" { "Manuscript font".into() } else { self.variant.clone() })
    }

    pub fn path(&self, library_dir: &Path, m: &str) -> PathBuf {
        font_dir(library_dir, m).join(&self.file)
    }
}

/// Every font of a manuscript, the default first, then by variant name.
pub fn list(store: &Store, m: &str) -> Result<Vec<FontEntry>, String> {
    let recs = store.list_records(COLLECTION_FONT, m, None).map_err(|e| e.to_string())?;
    let mut v: Vec<FontEntry> = recs.iter().filter_map(|r| FontEntry::from_record(&r.key, &r.body)).collect();
    v.sort_by(|a, b| (a.variant != "default", &a.variant).cmp(&(b.variant != "default", &b.variant)));
    Ok(v)
}

/// Store the file once under its hash; returns (file name, media type, sha256). The bytes are
/// checked first ([`crate::fontcheck::check`]): a damaged or hostile file is refused, never stored.
pub fn write_file(dir: &Path, bytes: &[u8]) -> Result<(String, &'static str, String), String> {
    if bytes.len() > MAX_FONT_BYTES {
        return Err(format!("a font is at most {} MB", MAX_FONT_BYTES >> 20));
    }
    let checked = crate::fontcheck::check(bytes).map_err(|e| format!("not a usable font: {e}"))?;
    let (ext, media) = (checked.kind.ext(), checked.kind.media_type());
    let sha = {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    let file = format!("{sha}.{ext}");
    let path = dir.join(&file);
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if !path.exists() {
        let tmp = dir.join(format!(".{file}.tmp"));
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    }
    Ok((file, media, sha))
}

/// The record body of a font.
pub fn body(file: &str, media: &str, sha: &str, bytes: usize, variant: &str, label: Option<&str>, family: Option<&str>) -> Value {
    json!({"file": file, "media_type": media, "sha256": sha, "bytes": bytes, "variant": variant, "label": label, "family": family, "hand": null, "borrowed": null})
}

/// Add (or replace) a font of manuscript `m` from its bytes: the file under the library and the
/// versioned record, written as `author`.
pub fn save(store: &Store, library_dir: &Path, m: &str, variant: &str, label: Option<&str>, bytes: &[u8], author: &Author) -> Result<FontEntry, String> {
    let key = variant_key(variant).ok_or("a variant is 1-40 of A-Z a-z 0-9 _ -")?;
    if let Some(l) = label {
        if l.len() > 120 || l.contains('\0') {
            return Err("the label is at most 120 bytes".into());
        }
    }
    let (file, media, sha) = write_file(&font_dir(library_dir, m), bytes)?;
    let variant = key.strip_prefix("font.").unwrap_or("default").to_string();
    let b = body(&file, media, &sha, bytes.len(), &variant, label, None);
    store.put_record(&RecordWrite { collection: COLLECTION_FONT, manuscript: m, key: &key, page: None, body: b.clone() }, author).map_err(|e| e.to_string())?;
    FontEntry::from_record(&key, &b).ok_or_else(|| "bad font record".into())
}

/// Remove a font of manuscript `m` (the record; the file stays, since another variant may share
/// it, and is dropped with the manuscript). Returns whether there was one.
pub fn remove(store: &Store, m: &str, variant: &str, author: &Author) -> Result<bool, String> {
    let key = variant_key(variant).ok_or("a variant is 1-40 of A-Z a-z 0-9 _ -")?;
    if store.get_record(COLLECTION_FONT, m, &key).map_err(|e| e.to_string())?.is_none() {
        return Ok(false);
    }
    store.delete_record(COLLECTION_FONT, m, &key, author).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_lists_and_dedupes_font_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("w.db")).unwrap();
        let who: Author = "reader".parse().unwrap();
        let ttf = include_bytes!("../../ws-native/tests/fixtures/liga-test.ttf").to_vec();
        let a = save(&store, dir.path(), "m", "default", Some("Book hand"), &ttf, &who).unwrap();
        let b = save(&store, dir.path(), "m", "alpha_x", None, &ttf, &who).unwrap();
        assert_eq!(a.file, b.file, "one file per content");
        assert!(a.path(dir.path(), "m").is_file());
        let all = list(&store, "m").unwrap();
        assert_eq!(all.iter().map(|f| f.variant.as_str()).collect::<Vec<_>>(), ["default", "alpha_x"]);
        assert_eq!(all[0].name(), "Book hand");
        assert_eq!(all[1].name(), "alpha_x");
        assert!(save(&store, dir.path(), "m", "bad name", None, &ttf, &who).is_err());
        assert!(save(&store, dir.path(), "m", "x", None, b"not a font", &who).is_err());
        // a valid magic is not enough: a truncated or garbled font is refused and not stored
        assert!(save(&store, dir.path(), "m", "x", None, b"OTTO", &who).is_err());
        assert!(save(&store, dir.path(), "m", "x", None, &ttf[..ttf.len() / 2], &who).is_err());
        assert_eq!(list(&store, "m").unwrap().len(), 2);
        // removing a font
        assert!(remove(&store, "m", "alpha_x", &who).unwrap());
        assert!(!remove(&store, "m", "alpha_x", &who).unwrap());
        assert_eq!(list(&store, "m").unwrap().iter().map(|f| f.variant.as_str()).collect::<Vec<_>>(), ["default"]);
        assert_eq!(sniff(b"wOF2...."), Some(("woff2", "font/woff2")));
        assert_eq!(variant_key(""), Some("font".into()));
    }
}

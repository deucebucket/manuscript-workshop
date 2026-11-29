//! The record of an import: `provenance.json` beside the originals, the
//! checks that make a file a trusted original, and the store rows.
//! Shared by the IIIF mirror and the folder import.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use ws_core::{Author, ImageVersion, Manuscript, Page, Source};
use ws_store::Store;

pub const FILE_NAME: &str = "provenance.json";

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("invalid manuscript slug {0:?}: use lowercase letters, digits and '-'")]
    BadSlug(String),
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("manifest {from}: {msg}")]
    Manifest { from: String, msg: String },
    #[error(transparent)]
    Iiif(#[from] crate::iiif::IiifError),
    #[error("{path}: unreadable provenance: {msg}")]
    Provenance { path: PathBuf, msg: String },
    #[error(transparent)]
    Store(#[from] ws_store::StoreError),
    #[error("import worker failed: {0}")]
    Worker(String),
}
pub type Result<T> = std::result::Result<T, ImportError>;

pub fn io_err(path: &Path) -> impl FnOnce(io::Error) -> ImportError + '_ {
    move |source| ImportError::Io { path: path.to_path_buf(), source }
}

/// Contents of `provenance.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    /// The manifest URL or path, or the imported folder.
    pub source: Source,
    /// A copy of the IIIF manifest as imported; `null` for a folder.
    pub manifest: Option<Value>,
    /// When the latest import ran.
    pub fetched_ms: i64,
    pub pages: Vec<PageProvenance>,
    /// Descriptive metadata the import recorded (title, licence, attribution, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<SourceMetadata>,
}

/// What the source says about the manuscript. Licence and attribution are
/// always carried through, never dropped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceMetadata {
    pub title: Option<String>,
    pub shelfmark: Option<String>,
    pub institution: Option<String>,
    pub date: Option<String>,
    pub licence: Option<String>,
    pub attribution: Option<String>,
    pub source_url: Option<String>,
    /// The IIIF manifest's own identifier.
    pub manifest_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageProvenance {
    pub page: String,
    pub label: String,
    pub order: u32,
    /// Where the original bytes came from: an image URL or a file path.
    pub source_url: String,
    /// File name inside `source/`.
    pub file: String,
    pub bytes: u64,
    /// SHA-256 of the original bytes, lowercase hex.
    pub sha256: String,
    /// Pixel size read from the file itself.
    pub width: u32,
    pub height: u32,
    /// When this page's bytes were fetched.
    pub fetched_ms: i64,
    /// Anomalies, e.g. `dims_mismatch: manifest 100x200, file 90x200`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Provenance {
    /// The provenance of an earlier import, if there was one.
    pub fn load(manuscript_dir: &Path) -> Result<Option<Provenance>> {
        let path = manuscript_dir.join(FILE_NAME);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io_err(&path)(e)),
        };
        let mut loaded: Provenance =
            serde_json::from_str(&text).map_err(|e| ImportError::Provenance { path, msg: e.to_string() })?;
        for p in &mut loaded.pages {
            p.source_url = public_source(&p.source_url);
        }
        Ok(Some(loaded))
    }

    /// Replace `provenance.json` in one step, so a crash never leaves half a file.
    pub fn save(&self, manuscript_dir: &Path) -> Result<()> {
        let path = manuscript_dir.join(FILE_NAME);
        let part = part_path(&path);
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| ImportError::Provenance { path: path.clone(), msg: e.to_string() })?;
        std::fs::write(&part, text).map_err(io_err(&part))?;
        std::fs::rename(&part, &path).map_err(io_err(&path))
    }

    fn page(&self, page: &str) -> Option<&PageProvenance> {
        self.pages.iter().find(|p| p.page == page)
    }
}

/// A page's recorded source as it may be served: a URL as it is; an absolute local path
/// (`/data/x/a/b.jpg`, `/data/x/s.zip!/p1.jpg`, `/data/x/s.pdf#page=3`) reduced to its own name, so a record written
/// before only names were kept does not show where the import was read from.
pub fn public_source(s: &str) -> String {
    if s.contains("://") {
        return s.to_string();
    }
    let (path, rest) = match s.find("!/").or_else(|| s.find("#page=")) {
        Some(i) => s.split_at(i),
        None => (s, ""),
    };
    let absolute = path.starts_with('/') || path.starts_with('\\') || path.as_bytes().get(1) == Some(&b':');
    if !absolute {
        return s.to_string();
    }
    format!("{}{rest}", ws_core::path_basename(path))
}

/// `x.jpg` → `x.jpg.part`: where a file is written until it is verified.
pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// Where one manuscript lives under the library root.
#[derive(Debug, Clone)]
pub struct Layout {
    pub slug: String,
    pub manuscript_dir: PathBuf,
    pub source_dir: PathBuf,
}

impl Layout {
    /// Checks the slug; creates nothing.
    pub fn new(library_root: &Path, slug: &str) -> Result<Layout> {
        let ok = !slug.is_empty()
            && !slug.starts_with('-')
            && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        if !ok {
            return Err(ImportError::BadSlug(slug.to_string()));
        }
        let manuscript_dir = library_root.join("manuscripts").join(slug);
        Ok(Layout { slug: slug.to_string(), source_dir: manuscript_dir.join("source"), manuscript_dir })
    }

    pub fn create_dirs(&self) -> Result<()> {
        std::fs::create_dir_all(&self.source_dir).map_err(io_err(&self.source_dir))
    }

    /// Path of an original relative to the library root, as stored in `ImageVersion`.
    pub fn rel_path(&self, file: &str) -> String {
        format!("manuscripts/{}/source/{file}", self.slug)
    }
}

/// One page an import wants to have on disk.
#[derive(Debug, Clone)]
pub struct PageSpec {
    pub order: u32,
    pub page: String,
    pub label: String,
    pub source_url: String,
    /// File name inside `source/`.
    pub file: String,
    /// Pixel size the source claims, if it claims one.
    pub declared: Option<(u32, u32)>,
    /// The IIIF image service to take the original from at full size; `source_url` is then the
    /// image the manifest names, which is used when the service does not work.
    pub service: Option<crate::iiif::ImageService>,
}

/// What a file on disk actually is.
#[derive(Debug, Clone, PartialEq)]
pub struct FileFacts {
    pub bytes: u64,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    /// Where an IIIF image service request really got the bytes, when it did.
    pub fetched: Option<crate::iiif_image::FetchedImage>,
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether an image file that starts with `head` and ends with `tail` was cut short. Only
/// formats with a closing marker can be told (JPEG: end-of-image `FF D9`; PNG: the `IEND` chunk);
/// anything else passes here and is left to the decoder.
pub fn truncation(head: &[u8], tail: &[u8]) -> Option<&'static str> {
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let ended = tail.windows(2).any(|w| w == [0xFF, 0xD9]);
        return (!ended).then_some("the JPEG is cut short (it has no end-of-image marker): the file is incomplete or damaged");
    }
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        let ended = tail.len() >= 8 && &tail[tail.len() - 8..tail.len() - 4] == b"IEND";
        return (!ended).then_some("the PNG is cut short (it has no IEND chunk): the file is incomplete or damaged");
    }
    None
}

/// Hash a file and read its pixel size from the image header. A file
/// whose header does not decode is not an image, whatever its name says,
/// and a JPEG or PNG that was cut short is refused rather than stored.
pub fn inspect(path: &Path) -> std::result::Result<FileFacts, String> {
    let io = |e: io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::File::open(path).map_err(io)?;
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    let mut head = Vec::new();
    let mut tail: Vec<u8> = Vec::new();
    loop {
        let n = file.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        if head.len() < 16 {
            head.extend_from_slice(&buf[..n.min(16 - head.len())]);
        }
        tail.extend_from_slice(&buf[..n]);
        let keep = tail.len().saturating_sub(64);
        tail.drain(..keep);
        bytes += n as u64;
    }
    if let Some(why) = truncation(&head, &tail) {
        return Err(format!("{}: {why}", path.display()));
    }
    let (width, height) = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(io)?
        .into_dimensions()
        .map_err(|e| format!("not a decodable image: {e}"))?;
    Ok(FileFacts { bytes, sha256: hex(&hasher.finalize()), width, height, fetched: None })
}

/// Verify a finished `.part` file and move it into place. It must hash to
/// `expected_sha256` (what was sent, or the file it was copied from) and
/// decode as an image. On any failure the `.part` file is removed.
pub fn install(part: &Path, dest: &Path, expected_sha256: &str) -> std::result::Result<FileFacts, String> {
    let verified = inspect(part).and_then(|facts| {
        if facts.sha256 != expected_sha256 {
            return Err(format!("hash mismatch after write: expected {expected_sha256}, file has {}", facts.sha256));
        }
        std::fs::rename(part, dest).map_err(|e| format!("{}: {e}", dest.display()))?;
        Ok(facts)
    });
    if verified.is_err() {
        let _ = std::fs::remove_file(part);
    }
    verified
}

/// The original already on disk for `spec`, if it can be trusted: it
/// decodes, and it still has the hash an earlier import recorded for it.
///
/// A file whose hash no longer matches its record is deleted here, before
/// the page is fetched again. If that fetch then fails, nothing is left
/// under the final name, so a file found there without a record can only
/// be one `install` verified.
pub fn existing(layout: &Layout, prior: Option<&Provenance>, spec: &PageSpec) -> Result<Option<PageProvenance>> {
    let dest = layout.source_dir.join(&spec.file);
    if !dest.is_file() {
        return Ok(None);
    }
    let Ok(facts) = inspect(&dest) else { return Ok(None) };
    let earlier = prior.and_then(|p| p.page(&spec.page));
    if earlier.is_some_and(|r| r.sha256 != facts.sha256) {
        std::fs::remove_file(&dest).map_err(io_err(&dest))?;
        return Ok(None);
    }
    // A file with no record was verified before its rename by a run that
    // did not finish; its fetch time is that file's modification time.
    let fetched_ms = earlier.map(|r| r.fetched_ms).or_else(|| modified_ms(&dest)).unwrap_or_default();
    let mut rec = record(spec, &facts, fetched_ms);
    if let Some(e) = earlier {
        // Where the bytes really came from was recorded when they were fetched.
        rec.source_url = e.source_url.clone();
        rec.notes = e.notes.clone();
    }
    Ok(Some(rec))
}

fn modified_ms(path: &Path) -> Option<i64> {
    let since = path.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(since.as_millis()).ok()
}

pub fn record(spec: &PageSpec, facts: &FileFacts, fetched_ms: i64) -> PageProvenance {
    let mut notes = Vec::new();
    if let Some((w, h)) = spec.declared {
        if (w, h) != (facts.width, facts.height) {
            notes.push(format!("dims_mismatch: manifest {w}x{h}, file {}x{}", facts.width, facts.height));
        }
    }
    let mut source_url = spec.source_url.clone();
    if let Some(f) = &facts.fetched {
        source_url = f.url.clone();
        notes.extend(f.note.clone());
    }
    PageProvenance {
        page: spec.page.clone(),
        label: spec.label.clone(),
        order: spec.order,
        source_url,
        file: spec.file.clone(),
        bytes: facts.bytes,
        sha256: facts.sha256.clone(),
        width: facts.width,
        height: facts.height,
        fetched_ms,
        notes,
    }
}

/// Finish an import: write `provenance.json`, then upsert the manuscript
/// and its pages. Each page that is new or changed is stored together
/// with one `manuscript.imported` event, so re-running an import emits
/// nothing.
///
/// Events are authored `agent:importer`: an import runs from the
/// operator's CLI, under no user or agent credential.
/// TODO: take the author from the caller once the CLI has one to pass.
pub fn commit(
    store: &Store,
    layout: &Layout,
    manuscript: &Manuscript,
    manifest: Option<Value>,
    mut pages: Vec<PageProvenance>,
) -> Result<()> {
    pages.sort_by_key(|p| p.order);
    let provenance = Provenance {
        source: manuscript.source.clone(),
        manifest,
        fetched_ms: manuscript.imported_ms,
        pages,
        metadata: None,
    };
    provenance.save(&layout.manuscript_dir)?;

    store.upsert_manuscript(manuscript)?;
    for r in &provenance.pages {
        store_page(store, layout, r)?;
    }
    Ok(())
}

/// Upsert one page row (and its `manuscript.imported` event when it is new
/// or changed). The manuscript row must exist. Returns the stored page.
pub fn store_page(store: &Store, layout: &Layout, r: &PageProvenance) -> Result<Page> {
    let author = Author::Agent("importer".to_string());
    let page = Page {
        manuscript: layout.slug.clone(),
        page: r.page.clone(),
        label: r.label.clone(),
        order: r.order,
        image: ImageVersion {
            sha256: r.sha256.clone(),
            width: r.width,
            height: r.height,
            rel_path: layout.rel_path(&r.file),
        },
    };
    let payload = json!({
        "manuscript": page.manuscript,
        "page": page.page,
        "label": page.label,
        "order": page.order,
        "sha256": page.image.sha256,
        "width": page.image.width,
        "height": page.image.height,
    });
    store.upsert_page_with_event(&page, &author, payload)?;
    Ok(page)
}

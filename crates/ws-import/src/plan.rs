//! The types an import front door sees: the plan shown to the user, the
//! edits they make, and the contexts the importer runs in.
use crate::resolver::ManifestResolver;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use ws_library::iiif_image::DEFAULT_MAX_PX;
use ws_library::mirror::RetryPolicy;
use ws_library::net_policy::NetPolicy;
use ws_store::Store;
use ws_tiles::TileCache;

pub use ws_library::provenance::SourceMetadata as Metadata;

/// What kind of thing an input is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Folder,
    Zip,
    Pdf,
    IiifManifest,
    IiifCollection,
    Catalogue,
    /// A catalogue or viewer page; a [`ManifestResolver`] finds its manifest.
    WebPage,
}

impl SourceKind {
    /// Whether `start` can import this kind directly (collections,
    /// catalogues and web pages first have to be narrowed to a manifest).
    pub fn is_importable(self) -> bool {
        matches!(self, SourceKind::Folder | SourceKind::Zip | SourceKind::Pdf | SourceKind::IiifManifest)
    }
}

/// Where one page's image comes from. Adjacently tagged (`{"type": "file", "value": "..."}`):
/// an internally tagged enum cannot hold a bare string, which `File` and `Url` are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum PageSource {
    File(PathBuf),
    /// An image file inside a zip.
    ZipEntry { archive: PathBuf, name: String },
    /// The image of page `index` (0-based) of a PDF.
    PdfPage { pdf: PathBuf, index: u32 },
    /// An IIIF image URL.
    Url(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedPage {
    pub label: String,
    pub source: PageSource,
    /// Pixel size, when it is known before the import.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// SHA-256 of the bytes that will be stored, for local sources.
    pub sha256: Option<String>,
    /// For an IIIF page: the image service the full-size image is requested from. `Url` is then
    /// the image the manifest names, used when the service does not work; `width` and `height`
    /// are the size that will be requested (the canvas size, within `iiif_max_px`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ws_library::iiif::ImageService>,
}

/// One manuscript listed by a collection or a catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionEntry {
    pub label: String,
    pub manifest_url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportPlan {
    pub kind: SourceKind,
    /// The input as resolved: a folder, file, or manifest URL (for a web
    /// page, the manifest found on it).
    pub input: String,
    pub metadata: Metadata,
    pub pages: Vec<PlannedPage>,
    pub warnings: Vec<String>,
    /// Slug of an existing manuscript this would duplicate.
    pub duplicate_of: Option<String>,
    pub collection_entries: Vec<CollectionEntry>,
}

/// The user's changes to a plan. `None` keeps what the source said.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetadataEdits {
    pub title: Option<String>,
    pub slug: Option<String>,
    pub shelfmark: Option<String>,
    pub institution: Option<String>,
    pub date: Option<String>,
    pub licence: Option<String>,
    pub attribution: Option<String>,
    pub allow_duplicate: bool,
}

/// An external program that renders PDF pages that are not one embedded image.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfRenderer {
    /// Program and leading arguments; run without a shell as
    /// `<argv...> <pdf> <page-number> <out.png>` (page numbers start at 1).
    pub argv: Vec<String>,
    pub timeout: Duration,
}

/// What `preview` needs. `Default` is a strict network policy and no extras.
#[derive(Clone, Default)]
pub struct PreviewCtx {
    pub net: NetPolicy,
    /// With both, the plan reports duplicates of what is already imported.
    pub store: Option<Store>,
    pub library_dir: Option<PathBuf>,
    pub pdf_renderer: Option<PdfRenderer>,
    /// Finds the manifest of a web page; default [`crate::HtmlResolver`].
    pub resolver: Option<Arc<dyn ManifestResolver>>,
    pub retry: Option<RetryPolicy>,
    /// Longest side requested from IIIF image services; `None`: the default.
    pub iiif_max_px: Option<u32>,
    pub pdf_limits: crate::PdfLimits,
}

/// What `start`, `remove` and `import_rows` run in. Cheap to clone.
#[derive(Clone)]
pub struct ImportCtx {
    pub store: Store,
    pub library_dir: PathBuf,
    pub tiles: TileCache,
    pub net: NetPolicy,
    pub pdf_renderer: Option<PdfRenderer>,
    pub retry: RetryPolicy,
    /// Longest side, in pixels, requested from IIIF image services (`0`: no limit).
    pub iiif_max_px: u32,
    pub pdf_limits: crate::PdfLimits,
}

impl ImportCtx {
    pub fn new(store: Store, library_dir: PathBuf, tiles: TileCache, net: NetPolicy) -> ImportCtx {
        ImportCtx { store, library_dir, tiles, net, pdf_renderer: None, retry: RetryPolicy::default(), iiif_max_px: DEFAULT_MAX_PX, pdf_limits: crate::PdfLimits::default() }
    }

    pub fn preview_ctx(&self) -> PreviewCtx {
        PreviewCtx {
            net: self.net,
            store: Some(self.store.clone()),
            library_dir: Some(self.library_dir.clone()),
            pdf_renderer: self.pdf_renderer.clone(),
            resolver: None,
            retry: Some(self.retry),
            iiif_max_px: Some(self.iiif_max_px),
            pdf_limits: self.pdf_limits,
        }
    }
}

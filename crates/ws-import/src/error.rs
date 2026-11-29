use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("{0}")]
    Unsupported(String),
    #[error("{0}: not found")]
    NotFound(String),
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: std::io::Error },
    #[error("fetching {url}: {msg}")]
    Fetch { url: String, msg: String },
    #[error("{0}")]
    Manifest(String),
    #[error("pdf {}: {msg}", path.display())]
    Pdf { path: PathBuf, msg: String },
    #[error("zip {}: {msg}", path.display())]
    Zip { path: PathBuf, msg: String },
    #[error("catalogue {}: {msg}", path.display())]
    Catalogue { path: PathBuf, msg: String },
    #[error("robots.txt of the site does not allow fetching {0}")]
    RobotsDisallowed(String),
    #[error("no IIIF manifest found at {0}")]
    NoManifest(String),
    #[error("already in the library as {0:?}; import it again only if you want a second copy")]
    Duplicate(String),
    #[error("a manuscript with the slug {0:?} already exists")]
    SlugTaken(String),
    #[error("refused: {0}")]
    Refused(String),
    #[error("no interrupted import of {0:?} (list them with `ws import --resume`)")]
    NoSuchImport(String),
    #[error("no such manuscript: {0}")]
    NoSuchManuscript(String),
    #[error(transparent)]
    Library(#[from] ws_library::provenance::ImportError),
    #[error(transparent)]
    Store(#[from] ws_store::StoreError),
}

pub type Result<T> = std::result::Result<T, ImportError>;

pub(crate) fn io_err(path: &std::path::Path) -> impl FnOnce(std::io::Error) -> ImportError + '_ {
    move |source| ImportError::Io { path: path.to_path_buf(), source }
}

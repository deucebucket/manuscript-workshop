//! The upload inbox: one exclusive directory per upload under `<data_dir>/inbox/`,
//! the kinds of file it may hold, and how an upload becomes an import input.
use crate::error::ApiError;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// What an uploaded file is, from its name and (checked) first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Zip,
    Pdf,
    Image,
    /// A CSV or TSV catalogue (also usable as a transcription table).
    Catalogue,
}

/// The kind a file name's extension allows, or `None` for anything else.
pub fn kind_of(name: &str) -> Option<FileKind> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match ext.as_str() {
        "zip" => FileKind::Zip,
        "pdf" => FileKind::Pdf,
        "jpg" | "jpeg" | "png" | "tif" | "tiff" => FileKind::Image,
        "csv" | "tsv" | "tab" => FileKind::Catalogue,
        _ => return None,
    })
}

/// Whether the first bytes of a file fit `kind` (a renamed file is refused).
pub fn sniff(kind: FileKind, head: &[u8]) -> bool {
    match kind {
        FileKind::Zip => head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06"),
        FileKind::Pdf => head.starts_with(b"%PDF"),
        FileKind::Image => {
            head.starts_with(&[0xFF, 0xD8, 0xFF])
                || head.starts_with(b"\x89PNG\r\n\x1a\n")
                || head.starts_with(b"II*\0")
                || head.starts_with(b"MM\0*")
        }
        FileKind::Catalogue => !head.contains(&0),
    }
}

/// The bytes needed to decide [`sniff`].
pub const SNIFF_LEN: usize = 8;

/// A plain file name from whatever the client sent: the last path
/// component, with anything unusual replaced; `None` when nothing is left.
pub fn safe_name(raw: &str) -> Option<String> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if base.is_empty() || base.starts_with('.') {
        return None;
    }
    let name: String = base
        .chars()
        .map(|c| if c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') { c } else { '_' })
        .take(120)
        .collect();
    Some(name)
}

/// 128 random bits as 32 hex digits.
pub fn random_id() -> String {
    rand::random::<[u8; 16]>().iter().map(|b| format!("{b:02x}")).collect()
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Create `dir` (and missing parents) readable by this user only.
pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)
}

/// Create the exclusive directory of one upload; fails if it exists.
pub fn create_upload_dir(root: &Path, id: &str) -> std::io::Result<PathBuf> {
    private_dir(root)?;
    let dir = root.join(id);
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(&dir)?;
    Ok(dir)
}

/// The files of an upload with their kinds, by name.
pub fn list(dir: &Path) -> Vec<(String, u64, FileKind)> {
    let mut out: Vec<(String, u64, FileKind)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_string();
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            Some((name.clone(), meta.len(), kind_of(&name)?))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// A lone zip, PDF or catalogue is the input itself; images make the
/// directory a folder. Anything else mixed together is refused.
pub fn check_mix(kinds: &[FileKind]) -> Result<(), ApiError> {
    let bad = |m: &str| Err(ApiError::BadRequest(m.to_string()));
    match kinds {
        [] => bad("no files were uploaded"),
        [_] => Ok(()),
        k if k.iter().all(|k| *k == FileKind::Image) => Ok(()),
        _ => bad("upload one zip, one PDF, one catalogue, or any number of page images, not a mix"),
    }
}

/// The path to import for the upload in `dir`.
pub fn input_path(dir: &Path) -> Result<PathBuf, ApiError> {
    let files = list(dir);
    match files.as_slice() {
        [] => Err(ApiError::BadRequest("the upload is empty".into())),
        [(name, _, kind)] if *kind != FileKind::Image => Ok(dir.join(name)),
        _ => Ok(dir.to_path_buf()),
    }
}

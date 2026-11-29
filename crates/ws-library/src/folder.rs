//! Import a manuscript from a folder of page images, ordered by natural
//! file name (`p2` before `p10`). Originals are copied byte for byte.
use crate::mirror::ImportReport;
use crate::provenance::{self, io_err, FileFacts, Layout, PageSpec, Provenance, Result};
use crate::slug::page_slugs;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use ws_core::{now_ms, Manuscript, Source};
use ws_store::Store;

/// Compare names with digit runs taken as numbers, ignoring case.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        digits.push(c);
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (m, n) = (run(&mut x), run(&mut y));
                // Without leading zeros, the longer number is the larger one.
                let by_value = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if by_value != Ordering::Equal {
                    return by_value;
                }
            }
            (Some(c), Some(d)) => {
                let by_char = c.to_lowercase().cmp(d.to_lowercase());
                if by_char != Ordering::Equal {
                    return by_char;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The extension an original is stored under, for the formats the workshop reads.
fn stored_extension(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some("jpg"),
        "png" => Some("png"),
        _ => None,
    }
}

/// Image files directly inside `dir`, in natural name order.
fn page_files(dir: &Path) -> Result<Vec<(PathBuf, String, &'static str)>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io_err(dir))? {
        let path = entry.map_err(io_err(dir))?.path();
        let Some(ext) = stored_extension(&path) else { continue };
        if !path.is_file() {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        files.push((path, name, ext));
    }
    files.sort_by(|a, b| natural_cmp(&a.1, &b.1));
    Ok(files)
}

/// Make sure `spec`'s original is in the library. Returns its facts and
/// whether it had to be copied.
fn copy_page(layout: &Layout, src: &Path, spec: &PageSpec) -> std::result::Result<(FileFacts, bool), String> {
    let wanted = provenance::inspect(src)?;
    let dest = layout.source_dir.join(&spec.file);
    if dest.is_file() && provenance::inspect(&dest).is_ok_and(|have| have.sha256 == wanted.sha256) {
        return Ok((wanted, false));
    }
    let part = provenance::part_path(&dest);
    if let Err(e) = std::fs::copy(src, &part) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{}: {e}", part.display()));
    }
    Ok((provenance::install(&part, &dest, &wanted.sha256)?, true))
}

/// Import the `.jpg`/`.jpeg`/`.png` files directly inside `dir` as the
/// pages of manuscript `slug`. `downloaded` counts files copied in.
/// A file that does not decode as an image is reported in `failed`.
pub fn import_folder(
    store: &Store,
    library_root: &Path,
    slug: &str,
    title: &str,
    dir: &Path,
) -> Result<ImportReport> {
    let layout = Layout::new(library_root, slug)?;
    let files = page_files(dir)?;
    layout.create_dirs()?;
    let prior = Provenance::load(&layout.manuscript_dir)?;
    let imported_ms = now_ms();

    let labels: Vec<String> = files
        .iter()
        .map(|(path, name, _)| path.file_stem().map_or_else(|| name.clone(), |s| s.to_string_lossy().into_owned()))
        .collect();
    let mut report = ImportReport::default();
    let mut records = Vec::new();
    for (i, (((src, _, ext), label), page)) in files.iter().zip(&labels).zip(page_slugs(&labels)).enumerate() {
        let spec = PageSpec {
            order: i as u32 + 1,
            file: format!("{:04}-{page}.{ext}", i + 1),
            page,
            label: label.clone(),
            // The folder's own name and the file's, not where the folder is on this machine.
            source_url: format!("{}/{}", ws_core::path_basename(&dir.to_string_lossy()), src.file_name().unwrap_or_default().to_string_lossy()),
            declared: None,
            service: None,
        };
        match copy_page(&layout, src, &spec) {
            Ok((facts, copied)) => {
                let earlier = prior.as_ref().and_then(|p| p.pages.iter().find(|r| r.page == spec.page));
                let fetched_ms = match earlier {
                    Some(r) if !copied && r.sha256 == facts.sha256 => r.fetched_ms,
                    _ => imported_ms,
                };
                if copied {
                    report.downloaded += 1;
                } else {
                    report.skipped += 1;
                }
                records.push(provenance::record(&spec, &facts, fetched_ms));
            }
            Err(reason) => report.failed.push((spec.page, reason)),
        }
    }

    let manuscript = Manuscript {
        slug: slug.to_string(),
        title: title.to_string(),
        source: Source::Folder { path: ws_core::path_basename(&dir.to_string_lossy()) },
        license: None,
        imported_ms,
    };
    provenance::commit(store, &layout, &manuscript, None, records)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut names = vec!["p10.jpg", "P2.jpg", "p1.png", "p02b.jpg", "a.jpg", "p.jpg", "p007.jpg"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["a.jpg", "p.jpg", "p1.png", "P2.jpg", "p02b.jpg", "p007.jpg", "p10.jpg"]);
        assert_eq!(natural_cmp("p2", "p2"), Ordering::Equal);
        assert_ne!(natural_cmp("p02", "p2"), Ordering::Equal);
    }

    #[test]
    fn only_readable_formats_are_pages() {
        assert_eq!(stored_extension(Path::new("a/p1.JPEG")), Some("jpg"));
        assert_eq!(stored_extension(Path::new("p1.png")), Some("png"));
        assert_eq!(stored_extension(Path::new("notes.txt")), None);
        assert_eq!(stored_extension(Path::new("README")), None);
    }
}

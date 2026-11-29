//! Plans for local sources: folder, zip, PDF and catalogue file.
use crate::catalogue;
use crate::error::{io_err, ImportError, Result};
use crate::loader::{dimensions, is_tiff, Loader, IMAGE_EXTENSIONS};
use crate::pdf;
use crate::zipguard::{self, Limits};
use crate::plan::{CollectionEntry, ImportPlan, Metadata, PageSource, PdfRenderer, PlannedPage, SourceKind};
use rayon::prelude::*;
use sha2::{Digest, Sha256};
use std::path::Path;
use ws_library::folder::natural_cmp;
use ws_library::provenance::{hex, inspect};

fn empty_plan(kind: SourceKind, input: &Path, title: String) -> ImportPlan {
    ImportPlan {
        kind,
        input: input.to_string_lossy().into_owned(),
        metadata: Metadata { title: Some(title), ..Metadata::default() },
        pages: Vec::new(),
        warnings: Vec::new(),
        duplicate_of: None,
        collection_entries: Vec::new(),
    }
}

/// A readable title from a file or folder name.
fn title_of(path: &Path) -> String {
    let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
    let t = name.map(|n| n.to_string_lossy().replace('_', " ")).unwrap_or_default();
    let t = t.trim();
    if t.is_empty() { "Untitled manuscript".to_string() } else { t.to_string() }
}

fn has_image_ext(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn stem(name: &str) -> String {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.rsplit_once('.').map_or(base, |(s, _)| s).to_string()
}

/// One image file as a one-page manuscript.
fn single_image(path: &Path) -> Result<ImportPlan> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut plan = empty_plan(SourceKind::Folder, path, title_of(path));
    let page = if is_tiff(&name) {
        dimensions(&std::fs::read(path).map_err(io_err(path))?).map(|(w, h)| (w, h, None))
    } else {
        inspect(path).map(|f| (f.width, f.height, Some(f.sha256)))
    };
    match page {
        Ok((w, h, sha256)) => plan.pages.push(PlannedPage {
            label: stem(&name),
            source: PageSource::File(path.to_path_buf()),
            width: Some(w),
            height: Some(h),
            sha256,
            service: None,
        }),
        Err(why) => plan.warnings.push(format!("{name}: cannot be imported ({why})")),
    }
    Ok(plan)
}

pub(crate) fn folder(dir: &Path) -> Result<ImportPlan> {
    if dir.is_file() {
        return single_image(dir);
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io_err(dir))? {
        let path = entry.map_err(io_err(dir))?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_file() && has_image_ext(&name) && !name.starts_with('.') {
            files.push((name, path));
        }
    }
    files.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    let inspected: Vec<(String, std::result::Result<PlannedPage, String>)> = files
        .par_iter()
        .map(|(name, path)| {
            let label = stem(name);
            let page = if is_tiff(name) {
                let dims = image::ImageReader::open(path)
                    .and_then(|r| r.with_guessed_format())
                    .map_err(|e| e.to_string())
                    .and_then(|r| r.into_dimensions().map_err(|e| e.to_string()));
                dims.map(|(w, h)| PlannedPage {
                    label: label.clone(),
                    source: PageSource::File(path.clone()),
                    width: Some(w),
                    height: Some(h),
                    sha256: None,
                    service: None,
                })
            } else {
                inspect(path).map(|f| PlannedPage {
                    label: label.clone(),
                    source: PageSource::File(path.clone()),
                    width: Some(f.width),
                    height: Some(f.height),
                    sha256: Some(f.sha256),
                    service: None,
                })
            };
            (name.clone(), page)
        })
        .collect();
    let mut plan = empty_plan(SourceKind::Folder, dir, title_of(dir));
    for (name, page) in inspected {
        match page {
            Ok(p) => plan.pages.push(p),
            Err(why) => plan.warnings.push(format!("{name}: skipped ({why})")),
        }
    }
    if plan.pages.is_empty() {
        plan.warnings.push("the folder has no jpg, png or tif page images".into());
    }
    Ok(plan)
}

pub(crate) fn zip(path: &Path) -> Result<ImportPlan> {
    let zerr = |msg: String| ImportError::Zip { path: path.to_path_buf(), msg };
    let file = std::fs::File::open(path).map_err(io_err(path))?;
    let mut archive = ::zip::ZipArchive::new(file).map_err(|e| zerr(e.to_string()))?;
    let (mut names, notes) = zipguard::list_images(&mut archive, &Limits::default()).map_err(zerr)?;
    drop(archive);
    names.sort_by(|a, b| natural_cmp(a, b));
    let mut plan = empty_plan(SourceKind::Zip, path, title_of(path));
    plan.warnings.extend(notes);
    let mut loader = Loader::new(None, Default::default());
    for name in names {
        let source = PageSource::ZipEntry { archive: path.to_path_buf(), name: name.clone() };
        match loader.load(&source).and_then(|(bytes, _)| Ok((dimensions(&bytes)?, hex(&Sha256::digest(&bytes))))) {
            Ok(((w, h), sha)) => plan.pages.push(PlannedPage {
                label: stem(&name),
                source,
                width: Some(w),
                height: Some(h),
                sha256: Some(sha),
                service: None,
            }),
            Err(why) => plan.warnings.push(format!("{name}: skipped ({why})")),
        }
    }
    if plan.pages.is_empty() {
        plan.warnings.push("the zip has no jpg, png or tif page images".into());
    }
    Ok(plan)
}

pub(crate) fn pdf(path: &Path, renderer: Option<&PdfRenderer>, limits: &pdf::PdfLimits) -> Result<ImportPlan> {
    let doc = pdf::open(path, limits).map_err(|msg| ImportError::Pdf { path: path.to_path_buf(), msg })?;
    let mut plan = empty_plan(SourceKind::Pdf, path, title_of(path));
    for (i, id) in pdf::page_ids(&doc).into_iter().enumerate() {
        let n = i + 1;
        let source = PageSource::PdfPage { pdf: path.to_path_buf(), index: i as u32 };
        match pdf::extract_page(&doc, id, limits) {
            Ok(img) => {
                let dims = dimensions(&img.bytes);
                let (width, height) = dims.map_or((None, None), |(w, h)| (Some(w), Some(h)));
                plan.pages.push(PlannedPage {
                    label: format!("p{n}"),
                    source,
                    width,
                    height,
                    sha256: Some(hex(&Sha256::digest(&img.bytes))),
                    service: None,
                });
            }
            Err(why) if renderer.is_some() => {
                plan.warnings.push(format!("page {n}: {why}; it will be rendered with the configured renderer"));
                plan.pages.push(PlannedPage { label: format!("p{n}"), source, width: None, height: None, sha256: None, service: None });
            }
            Err(why) => plan.warnings.push(format!(
                "page {n}: {why}; it is not imported (set [import] pdf_renderer to import such pages)"
            )),
        }
    }
    if plan.pages.is_empty() {
        plan.warnings.push("no page of the PDF can be imported".into());
    }
    Ok(plan)
}

pub(crate) fn catalogue_file(path: &Path) -> Result<ImportPlan> {
    let cat = catalogue::read(path)?;
    let mut plan = empty_plan(SourceKind::Catalogue, path, title_of(path));
    if cat.detected.manifest.is_none() {
        plan.warnings.push("no column holds IIIF manifest URLs".into());
    }
    let mut missing = 0;
    for row in &cat.rows {
        match &row.manifest_url {
            Some(url) => plan.collection_entries.push(CollectionEntry { label: row.label(), manifest_url: url.clone() }),
            None => missing += 1,
        }
    }
    if missing > 0 {
        plan.warnings.push(format!("{missing} of {} rows have no manifest URL", cat.rows.len()));
    }
    Ok(plan)
}


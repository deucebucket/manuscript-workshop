//! Reading each planned page and putting its original into the library.
use crate::error::{ImportError, Result};
use crate::loader::{stored_ext, Loader};
use crate::plan::{ImportPlan, PageSource};
use crate::session::Session;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use ws_library::mirror::{fetch_page, Http, CONCURRENT_DOWNLOADS};
use ws_library::provenance::{self, hex, Layout, PageSpec, Provenance};
use ws_library::slug::page_slugs;

/// A local path as it is recorded: relative to the library root when it lies inside it, else the
/// absolute path it was read from on this machine. Never relative to the working directory,
/// which means nothing once the import has ended.
pub(crate) fn recorded_path(path: &str, library: &Path) -> String {
    let Ok(abs) = std::fs::canonicalize(path) else { return path.to_string() };
    let root = std::fs::canonicalize(library).unwrap_or_else(|_| library.to_path_buf());
    abs.strip_prefix(&root).unwrap_or(&abs).to_string_lossy().into_owned()
}

fn describe(src: &PageSource, library: &Path) -> String {
    let rec = |p: &Path| recorded_path(&p.to_string_lossy(), library);
    match src {
        PageSource::File(p) => rec(p),
        PageSource::ZipEntry { archive, name } => format!("{}!/{name}", rec(archive)),
        PageSource::PdfPage { pdf, index } => format!("{}#page={}", rec(pdf), index + 1),
        PageSource::Url(u) => u.clone(),
    }
}

pub(crate) fn transfer_pages(sess: &mut Session<'_>, plan: &ImportPlan) -> Result<()> {
    let labels: Vec<String> = plan.pages.iter().map(|p| p.label.clone()).collect();
    let slugs = page_slugs(&labels);
    let mut loader = Loader::new(sess.ctx.pdf_renderer.clone());
    let mut remote = Vec::new();
    // What an earlier (interrupted) run stored: a page whose original is on disk with the hash the
    // plan expects is kept as it is, without reading its source again.
    let prior = Provenance::load(&sess.layout.manuscript_dir)?;
    for (i, (page, slug)) in plan.pages.iter().zip(slugs).enumerate() {
        let order = i as u32 + 1;
        let declared = page.width.zip(page.height);
        let mut spec = PageSpec {
            order,
            page: slug,
            label: page.label.clone(),
            source_url: describe(&page.source, &sess.ctx.library_dir),
            file: String::new(),
            declared,
        };
        if let PageSource::Url(_) = &page.source {
            spec.file = format!("{order:04}-{}.jpg", spec.page);
            remote.push(spec);
            continue;
        }
        if sess.cancelled() {
            return Ok(());
        }
        if let (Some(ext), Some(want)) = (stored_ext_of(&page.source), page.sha256.as_deref()) {
            spec.file = format!("{order:04}-{}.{ext}", spec.page);
            match provenance::existing(&sess.layout, prior.as_ref(), &spec)? {
                Some(rec) if rec.sha256 == want => {
                    sess.accept_record(rec)?;
                    continue;
                }
                _ => spec.file.clear(),
            }
        }
        match loader.load(&page.source) {
            Ok((bytes, ext)) => {
                spec.file = format!("{order:04}-{}.{ext}", spec.page);
                match write_original(&sess.layout, &spec, &bytes) {
                    Ok(facts) => sess.accept(&spec, facts)?,
                    Err(why) => sess.reject(&spec.page, why),
                }
            }
            Err(why) => sess.reject(&spec.page, why),
        }
    }
    if !remote.is_empty() {
        download(sess, remote)?;
    }
    Ok(())
}

/// The extension a local image is stored under, known before it is read (a PDF page's is not).
fn stored_ext_of(src: &PageSource) -> Option<&'static str> {
    match src {
        PageSource::File(p) => stored_ext(&p.to_string_lossy()),
        PageSource::ZipEntry { name, .. } => stored_ext(name),
        _ => None,
    }
}

fn write_original(layout: &Layout, spec: &PageSpec, bytes: &[u8]) -> std::result::Result<provenance::FileFacts, String> {
    let sha = hex(&Sha256::digest(bytes));
    let dest: PathBuf = layout.source_dir.join(&spec.file);
    if dest.is_file() {
        if let Ok(facts) = provenance::inspect(&dest) {
            if facts.sha256 == sha {
                return Ok(facts);
            }
        }
    }
    let part = provenance::part_path(&dest);
    // A fresh file, never written through a planted link or into a stale file.
    let _ = std::fs::remove_file(&part);
    let io = |e: std::io::Error| format!("{}: {e}", part.display());
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(io)?;
    std::io::Write::write_all(&mut file, bytes).map_err(io)?;
    file.sync_all().map_err(io)?;
    drop(file);
    provenance::install(&part, &dest, &sha)
}

fn download(sess: &mut Session<'_>, specs: Vec<PageSpec>) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| ImportError::Refused(format!("cannot start the download runtime: {e}")))?;
    let (layout, retry, net) = (sess.layout.clone(), sess.ctx.retry, sess.ctx.net);
    rt.block_on(async {
        let http = Http::new(net).map_err(ImportError::Refused)?;
        let prior = Provenance::load(&layout.manuscript_dir)?;
        let mut todo = Vec::new();
        for spec in specs {
            match provenance::existing(&layout, prior.as_ref(), &spec)? {
                Some(rec) => sess.accept_record(rec)?,
                None => todo.push(spec),
            }
        }
        let mut stream = futures_util::stream::iter(todo)
            .map(|spec| {
                let (http, layout) = (&http, &layout);
                async move {
                    let outcome = fetch_page(http, layout, &spec, retry).await;
                    (spec, outcome)
                }
            })
            .buffer_unordered(CONCURRENT_DOWNLOADS);
        while let Some((spec, outcome)) = stream.next().await {
            if sess.cancelled() {
                break;
            }
            match outcome {
                Ok(facts) => sess.accept(&spec, facts)?,
                Err(why) => sess.reject(&spec.page, why),
            }
        }
        Ok(())
    })
}


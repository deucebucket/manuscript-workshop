//! `preview`: turn an input into a plan, without changing anything.
use crate::dedupe::find_duplicate;
use crate::detect::{detect, detect_url, is_url, json_kind};
use crate::error::{io_err, ImportError, Result};
use crate::fetch::Fetcher;
use crate::manifest::{collection_items, metadata};
use crate::plan::{ImportPlan, PageSource, PlannedPage, PreviewCtx, SourceKind};
use crate::preview_local as local;
use crate::resolver::{HtmlResolver, ManifestResolver};
use serde_json::Value;
use std::path::Path;
use ws_library::iiif::parse_manifest;
use ws_library::iiif_image::{target_size, DEFAULT_MAX_PX};
use ws_library::mirror::MAX_MANIFEST_BYTES;
use ws_library::net_policy::RemoteUrl;

/// Sub-collections fetched when listing a collection, and how deep.
const MAX_SUB_COLLECTIONS: usize = 25;
const MAX_DEPTH: usize = 2;
const MAX_ENTRIES: usize = 20_000;
/// Most canvases of one manifest.
const MAX_CANVASES: usize = 50_000;

/// Look at `input` and say what importing it would do.
///
/// Reads local files, and fetches IIIF JSON and web pages through the
/// network policy; nothing is written. IIIF metadata is carried into the
/// plan, licence and attribution included.
pub fn preview(input: &str, ctx: &PreviewCtx) -> Result<ImportPlan> {
    let input = input.trim();
    // A local source is planned by its absolute path: the plan outlives the working directory
    // (it is recorded, and a resumed import runs elsewhere).
    let absolute;
    let input = if is_url(input) || input.is_empty() {
        input
    } else {
        absolute = std::fs::canonicalize(input).map_or_else(|_| input.to_string(), |p| p.to_string_lossy().into_owned());
        absolute.as_str()
    };
    let plan = match detect(input)? {
        SourceKind::Folder => local::folder(Path::new(input))?,
        SourceKind::Zip => local::zip(Path::new(input))?,
        SourceKind::Pdf => local::pdf(Path::new(input), ctx.pdf_renderer.as_ref(), &ctx.pdf_limits)?,
        SourceKind::Catalogue => local::catalogue_file(Path::new(input))?,
        SourceKind::IiifManifest | SourceKind::IiifCollection => iiif(input, ctx, false, false)?,
        SourceKind::WebPage => web_page(input, ctx)?,
    };
    finish(plan, ctx)
}

/// [`preview`] for an address that came from remote data (a collection entry, a search hit):
/// it only fetches. A manifest, a collection or a page to find a manifest on; it never looks at
/// the file system, so no value can make it read a local file.
pub fn preview_remote(url: &RemoteUrl, ctx: &PreviewCtx) -> Result<ImportPlan> {
    let url = url.as_str();
    let plan = match detect_url(url) {
        SourceKind::IiifManifest | SourceKind::IiifCollection => iiif(url, ctx, false, true)?,
        _ => web_page(url, ctx)?,
    };
    finish(plan, ctx)
}

fn finish(mut plan: ImportPlan, ctx: &PreviewCtx) -> Result<ImportPlan> {
    if let (Some(store), Some(lib)) = (&ctx.store, &ctx.library_dir) {
        if plan.kind.is_importable() {
            let hashes: Option<Vec<String>> = plan.pages.iter().map(|p| p.sha256.clone()).collect();
            let hashes = hashes.unwrap_or_default();
            plan.duplicate_of = find_duplicate(store, lib, &plan.metadata, &hashes, true)?;
        }
    }
    Ok(plan)
}

fn web_page(url: &str, ctx: &PreviewCtx) -> Result<ImportPlan> {
    let default;
    let resolver: &dyn ManifestResolver = match &ctx.resolver {
        Some(r) => r.as_ref(),
        None => {
            default = HtmlResolver::new(ctx.net, ctx.retry);
            &default
        }
    };
    let manifest = resolver.find_manifest(url)?.ok_or_else(|| ImportError::NoManifest(url.to_string()))?;
    // Whatever a resolver (or the page it read) names has to be a remote address: it is fetched
    // by `iiif`, which would read a local path if given one.
    let manifest = RemoteUrl::parse(&manifest)
        .filter(|m| ctx.net.check_url(m.as_str()).is_ok())
        .ok_or_else(|| ImportError::Refused(format!("the manifest found on {url} is not a public http(s) address: {manifest:?}")))?;
    let manifest = manifest.as_str();
    let mut plan = iiif(manifest, ctx, true, true)?;
    if manifest != url {
        plan.metadata.source_url = Some(url.to_string());
        plan.warnings.insert(0, format!("the IIIF manifest {manifest} was found on this page"));
    }
    Ok(plan)
}

/// `input` is an IIIF manifest or collection URL or file. `resolved` is set
/// when a resolver already vouched for it, so that non-JSON is an error
/// instead of another round of page-hunting.
/// With `remote`, `input` must be a URL and no file is ever read.
fn iiif(input: &str, ctx: &PreviewCtx, resolved: bool, remote: bool) -> Result<ImportPlan> {
    let fetcher = Fetcher::new(ctx.net, ctx.retry);
    if remote && !is_url(input) {
        return Err(ImportError::Refused(format!("{input:?} is not a web address")));
    }
    let (value, source_url) = if is_url(input) {
        let got = fetcher.get(input, MAX_MANIFEST_BYTES, false)?;
        match serde_json::from_slice::<Value>(&got.bytes) {
            Ok(v) => (v, Some(input.to_string())),
            Err(_) if !resolved => return web_page(input, ctx),
            Err(e) => return Err(ImportError::Manifest(format!("{input}: not JSON ({e})"))),
        }
    } else {
        let path = Path::new(input);
        let bytes = std::fs::read(path).map_err(io_err(path))?;
        let v = serde_json::from_slice(&bytes).map_err(|e| ImportError::Manifest(format!("{input}: not JSON ({e})")))?;
        (v, None)
    };
    match json_kind(&value) {
        Some(SourceKind::IiifManifest) => manifest_plan(&value, input, source_url, ctx.iiif_max_px.unwrap_or(DEFAULT_MAX_PX)),
        Some(SourceKind::IiifCollection) => collection_plan(&value, input, source_url, &fetcher),
        _ => Err(ImportError::Manifest(format!("{input}: not an IIIF manifest or collection"))),
    }
}

fn fallback_title(input: &str) -> String {
    let t = input.trim_end_matches('/').rsplit(['/', '\\']).find(|s| !s.is_empty() && *s != "manifest" && *s != "manifest.json");
    t.unwrap_or("Untitled manuscript").to_string()
}

fn carry_notes(plan: &mut ImportPlan) {
    if plan.metadata.licence.is_none() {
        plan.warnings.push("the source states no licence: check its terms of use before sharing".into());
    }
    if plan.metadata.attribution.is_none() {
        plan.warnings.push("the source states no attribution".into());
    }
}

fn manifest_plan(v: &Value, input: &str, source_url: Option<String>, max_px: u32) -> Result<ImportPlan> {
    let parsed = parse_manifest(v).map_err(|e| ImportError::Manifest(format!("{input}: {e}")))?;
    if parsed.canvases.len() > MAX_CANVASES {
        return Err(ImportError::Manifest(format!("{input}: {} canvases; the limit is {MAX_CANVASES}", parsed.canvases.len())));
    }
    let mut meta = metadata(v);
    meta.source_url = source_url;
    meta.licence = meta.licence.or(parsed.license.clone());
    if meta.title.is_none() {
        meta.title = Some(if parsed.title.is_empty() { fallback_title(input) } else { parsed.title.clone() });
    }
    if meta.manifest_id.is_none() {
        meta.manifest_id = meta.source_url.clone();
    }
    let (mut serviced, mut capped) = (0usize, 0usize);
    let pages = parsed
        .canvases
        .into_iter()
        .map(|c| {
            // From an image service the full image is fetched, at the canvas size or the cap.
            let size = if c.service.is_some() { target_size((c.width, c.height), max_px) } else { (c.width, c.height) };
            serviced += usize::from(c.service.is_some());
            capped += usize::from(c.service.is_some() && size != (c.width, c.height));
            PlannedPage {
                label: c.label,
                source: PageSource::Url(c.full_url),
                width: Some(size.0),
                height: Some(size.1),
                sha256: None,
                service: c.service,
            }
        })
        .collect();
    let mut plan = ImportPlan {
        kind: SourceKind::IiifManifest,
        input: input.to_string(),
        metadata: meta,
        pages,
        warnings: Vec::new(),
        duplicate_of: None,
        collection_entries: Vec::new(),
    };
    carry_notes(&mut plan);
    if capped > 0 {
        plan.warnings.push(format!(
            "{capped} of {serviced} page image(s) are larger than the {max_px}px limit (iiif_max_px) and will be fetched scaled down to it"
        ));
    }
    Ok(plan)
}

fn collection_plan(v: &Value, input: &str, source_url: Option<String>, fetcher: &Fetcher) -> Result<ImportPlan> {
    let mut meta = metadata(v);
    meta.source_url = source_url;
    if meta.title.is_none() {
        meta.title = Some(fallback_title(input));
    }
    let mut plan = ImportPlan {
        kind: SourceKind::IiifCollection,
        input: input.to_string(),
        metadata: meta,
        pages: Vec::new(),
        warnings: Vec::new(),
        duplicate_of: None,
        collection_entries: Vec::new(),
    };
    let mut rejected = 0;
    let mut first = collection_items(v, is_url(input).then_some(input));
    rejected += std::mem::take(&mut first.rejected);
    let mut pending = vec![(first, 0usize)];
    let mut fetched = 0;
    while let Some((items, depth)) = pending.pop() {
        // Ids from remote data also have to pass the network policy (no private or loopback literals).
        let (ok, blocked): (Vec<_>, Vec<_>) = items.entries.into_iter().partition(|e| fetcher.net.check_url(&e.manifest_url).is_ok());
        rejected += blocked.len();
        plan.collection_entries.extend(ok);
        for sub in items.sub_collections {
            if fetcher.net.check_url(&sub).is_err() {
                rejected += 1;
                continue;
            }
            if depth >= MAX_DEPTH || fetched >= MAX_SUB_COLLECTIONS {
                plan.warnings.push(format!("sub-collection {sub} was not listed (too deep or too many)"));
                continue;
            }
            fetched += 1;
            let body = fetcher.get(&sub, MAX_MANIFEST_BYTES, false).and_then(|f| {
                serde_json::from_slice::<Value>(&f.bytes).map_err(|e| ImportError::Manifest(format!("{sub}: {e}")))
            });
            match body {
                Ok(v) => {
                    let mut items = collection_items(&v, Some(&sub));
                    rejected += std::mem::take(&mut items.rejected);
                    pending.push((items, depth + 1));
                }
                Err(e) => plan.warnings.push(format!("sub-collection {sub}: {e}")),
            }
        }
    }
    if rejected > 0 {
        plan.warnings.push(format!("{rejected} listed item(s) were left out: not an absolute http(s) address, or an address that is refused (local or private)"));
    }
    if plan.collection_entries.len() > MAX_ENTRIES {
        plan.collection_entries.truncate(MAX_ENTRIES);
        plan.warnings.push(format!("only the first {MAX_ENTRIES} manifests are listed"));
    }
    if plan.collection_entries.is_empty() {
        plan.warnings.push("the collection lists no manifests".into());
    }
    Ok(plan)
}

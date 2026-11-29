//! Mirror a manuscript's originals from an IIIF manifest into the local
//! library. Resumable: an original is only ever present under its final
//! name after its bytes were hashed and checked, so a second run fetches
//! just what is missing.
use crate::iiif::parse_manifest;
pub use crate::iiif_image::DEFAULT_MAX_PX;
use crate::net_policy::{blocked_reason, dns_failure, NetPolicy};
pub use crate::provenance::{ImportError, Result};
use crate::provenance::{self, io_err, FileFacts, Layout, PageProvenance, PageSpec, Provenance};
use crate::slug::page_slugs;
use futures_util::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use ws_core::{now_ms, Manuscript, Source};
use ws_store::Store;

/// Sent on every request. Generic on purpose: nothing personal leaves the machine.
pub const USER_AGENT: &str = "manuscript-workshop/0.1";
/// Downloads in flight at once.
pub const CONCURRENT_DOWNLOADS: usize = 2;
/// Largest original accepted; a response longer than this is abandoned.
pub const MAX_IMAGE_BYTES: u64 = 1 << 30;
/// Largest manifest accepted.
pub const MAX_MANIFEST_BYTES: u64 = 64 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum ManifestSource {
    Url(String),
    File(PathBuf),
}

/// What one import run did. `failed` holds `(page, reason)`; run the
/// import again to retry those pages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportReport {
    pub downloaded: u32,
    pub skipped: u32,
    pub failed: Vec<(String, String)>,
}

/// How often a request is retried after a transient failure (network
/// error, 5xx, 408, 429). The delay doubles each time from `base_delay`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RetryPolicy {
    pub retries: u32,
    pub base_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy { retries: 4, base_delay: Duration::from_secs(2) }
    }
}

impl RetryPolicy {
    /// Delay before retry number `retry` (0-based).
    fn delay(&self, retry: u32) -> Duration {
        self.base_delay.saturating_mul(2u32.saturating_pow(retry))
    }
}

/// The guarded client and the policy it was built from.
pub struct Http {
    pub client: reqwest::Client,
    pub policy: NetPolicy,
    /// Longest side, in pixels, of an image requested from an IIIF image service (`0`: no limit).
    pub max_px: u32,
    /// Memory shared by the canvases being stitched from tiles.
    pub stitch: std::sync::Arc<crate::iiif_image::StitchBudget>,
    pub timeouts: crate::iiif_image::TileTimeouts,
}

impl Http {
    pub fn new(policy: NetPolicy) -> std::result::Result<Http, String> {
        let client = policy.client().map_err(|e| format!("HTTP client: {e}"))?;
        Ok(Http { client, policy, max_px: DEFAULT_MAX_PX, stitch: crate::iiif_image::StitchBudget::global(), timeouts: Default::default() })
    }

    /// The same client with its own stitching memory budget, in MiB (default: the process-wide one).
    pub fn with_stitch_budget_mib(mut self, mib: u32) -> Http {
        self.stitch = std::sync::Arc::new(crate::iiif_image::StitchBudget::new(mib));
        self
    }

    /// The same client with other deadlines for stitching tiles.
    pub fn with_tile_timeouts(mut self, timeouts: crate::iiif_image::TileTimeouts) -> Http {
        self.timeouts = timeouts;
        self
    }

    /// The same client with another cap on the size requested from IIIF image services.
    pub fn with_max_px(mut self, max_px: u32) -> Http {
        self.max_px = max_px;
        self
    }
}

pub enum Failure {
    /// Worth trying again.
    Transient(String),
    Permanent(String),
}

pub async fn with_retry<T, F, Fut>(policy: RetryPolicy, mut attempt: F) -> std::result::Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = std::result::Result<T, Failure>>,
{
    let mut retries = 0;
    loop {
        match attempt().await {
            Ok(v) => return Ok(v),
            Err(Failure::Permanent(msg)) => return Err(msg),
            Err(Failure::Transient(msg)) if retries >= policy.retries => {
                return Err(format!("{msg} (after {} attempts)", retries + 1));
            }
            Err(Failure::Transient(_)) => {
                tokio::time::sleep(policy.delay(retries)).await;
                retries += 1;
            }
        }
    }
}

/// A request the [`NetPolicy`] refuses is a permanent failure.
pub async fn get(http: &Http, url: &str) -> std::result::Result<reqwest::Response, Failure> {
    let refused = |why: String| Failure::Permanent(format!("blocked by network policy: {why}"));
    http.policy.check_url(url).map_err(|b| refused(b.to_string()))?;
    let sent = http.client.get(url).header(reqwest::header::USER_AGENT, USER_AGENT).send().await;
    let resp = sent.map_err(|e| {
        if let Some(why) = blocked_reason(&e) {
            return refused(why);
        }
        // A name that does not exist fails at once: asking again never helps.
        match dns_failure(&e) {
            Some(d) if !d.transient => Failure::Permanent(d.to_string()),
            Some(d) => Failure::Transient(d.to_string()),
            None => Failure::Transient(e.to_string()),
        }
    })?;
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let msg = format!("HTTP {status}");
    let transient = status.is_server_error()
        || status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS;
    Err(if transient { Failure::Transient(msg) } else { Failure::Permanent(msg) })
}

pub async fn fetch_manifest(http: &Http, url: &str) -> std::result::Result<Vec<u8>, Failure> {
    let mut resp = get(http, url).await?;
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| Failure::Transient(e.to_string()))? {
        if body.len() as u64 + chunk.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(Failure::Permanent(format!("larger than {MAX_MANIFEST_BYTES} bytes")));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The manifest and the name it is recorded under (its URL or path).
async fn load_manifest(
    source: &ManifestSource,
    http: &Http,
    retry: RetryPolicy,
) -> Result<(String, Value)> {
    let (from, bytes) = match source {
        ManifestSource::Url(url) => {
            let bytes = with_retry(retry, || fetch_manifest(http, url))
                .await
                .map_err(|msg| ImportError::Manifest { from: url.clone(), msg })?;
            (url.clone(), bytes)
        }
        ManifestSource::File(path) => {
            (path.to_string_lossy().into_owned(), std::fs::read(path).map_err(io_err(path))?)
        }
    };
    let manifest = serde_json::from_slice(&bytes)
        .map_err(|e| ImportError::Manifest { from: from.clone(), msg: format!("not JSON: {e}") })?;
    Ok((from, manifest))
}

/// One attempt at streaming `url` into `part`. Returns the SHA-256 of the bytes received.
pub(crate) async fn download_once(http: &Http, url: &str, part: &Path) -> std::result::Result<String, Failure> {
    let mut resp = get(http, url).await?;
    let disk = |e: std::io::Error| Failure::Permanent(format!("{}: {e}", part.display()));
    // A fresh file: never write through a planted link or into a stale file.
    let _ = tokio::fs::remove_file(part).await;
    let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(part).await.map_err(disk)?;
    let mut hasher = Sha256::new();
    let mut bytes = 0u64;
    while let Some(chunk) = resp.chunk().await.map_err(|e| Failure::Transient(e.to_string()))? {
        bytes += chunk.len() as u64;
        if bytes > MAX_IMAGE_BYTES {
            return Err(Failure::Permanent(format!("larger than {MAX_IMAGE_BYTES} bytes")));
        }
        hasher.update(&chunk);
        file.write_all(&chunk).await.map_err(disk)?;
    }
    file.sync_all().await.map_err(disk)?;
    Ok(provenance::hex(&hasher.finalize()))
}

/// Download one page to `<name>.part`, then verify and rename it. On
/// failure nothing is left behind for the page.
pub async fn fetch_page(
    http: &Http,
    layout: &Layout,
    spec: &PageSpec,
    retry: RetryPolicy,
) -> std::result::Result<FileFacts, String> {
    let dest = layout.source_dir.join(&spec.file);
    let part = provenance::part_path(&dest);
    let got = match &spec.service {
        Some(svc) => crate::iiif_image::fetch(http, svc, &spec.source_url, retry, &part).await.map(|(sha, from)| (sha, Some(from))),
        None => with_retry(retry, || download_once(http, &spec.source_url, &part)).await.map(|sha| (sha, None)),
    };
    match got {
        Ok((sha256, fetched)) => {
            let mut facts = blocking(move || provenance::install(&part, &dest, &sha256)).await.map_err(|e| e.to_string())??;
            facts.fetched = fetched;
            Ok(facts)
        }
        Err(msg) => {
            let _ = tokio::fs::remove_file(&part).await;
            Err(msg)
        }
    }
}

/// Run file hashing and SQLite work off the async threads.
pub async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(work).await.map_err(|e| ImportError::Worker(e.to_string()))
}

/// Import the manuscript an IIIF Presentation manifest describes under
/// `slug`. Per-page failures are reported, not returned as errors; pages
/// that made it are in the store either way.
///
/// The import takes a [`NetPolicy`] rather than an HTTP client and builds
/// its own, so no download can be made around the policy.
/// `NetPolicy::default()` reaches public hosts only.
pub async fn import_iiif(
    store: &Store,
    library_root: &Path,
    slug: &str,
    manifest: ManifestSource,
    policy: NetPolicy,
) -> Result<ImportReport> {
    import_iiif_with_retry(store, library_root, slug, manifest, policy, RetryPolicy::default()).await
}

/// [`import_iiif`] with a chosen retry policy.
pub async fn import_iiif_with_retry(
    store: &Store,
    library_root: &Path,
    slug: &str,
    manifest: ManifestSource,
    policy: NetPolicy,
    retry: RetryPolicy,
) -> Result<ImportReport> {
    import_iiif_with_options(store, library_root, slug, manifest, policy, retry, DEFAULT_MAX_PX).await
}

/// [`import_iiif_with_retry`] with a cap on the size requested from IIIF image services: the
/// longest side in pixels, `0` for no limit (`[import] iiif_max_px` in the configuration).
pub async fn import_iiif_with_options(
    store: &Store,
    library_root: &Path,
    slug: &str,
    manifest: ManifestSource,
    policy: NetPolicy,
    retry: RetryPolicy,
    max_px: u32,
) -> Result<ImportReport> {
    let layout = Layout::new(library_root, slug)?;
    let client = policy.client().map_err(|e| ImportError::Worker(format!("HTTP client: {e}")))?;
    let http = &Http { client, policy, max_px, stitch: crate::iiif_image::StitchBudget::global(), timeouts: Default::default() };
    let (manifest_from, manifest) = load_manifest(&manifest, http, retry).await?;
    let parsed = parse_manifest(&manifest)?;
    let labels: Vec<String> = parsed.canvases.iter().map(|c| c.label.clone()).collect();
    let specs: Vec<PageSpec> = parsed
        .canvases
        .iter()
        .zip(page_slugs(&labels))
        .enumerate()
        .map(|(i, (canvas, page))| PageSpec {
            order: i as u32 + 1,
            file: format!("{:04}-{page}.jpg", i + 1),
            page,
            label: canvas.label.clone(),
            source_url: canvas.full_url.clone(),
            declared: Some(match &canvas.service {
                Some(_) => crate::iiif_image::target_size((canvas.width, canvas.height), max_px),
                None => (canvas.width, canvas.height),
            }),
            service: canvas.service.clone(),
        })
        .collect();
    let imported_ms = now_ms();

    // What an earlier run already mirrored.
    let (mut records, todo) = blocking({
        let layout = layout.clone();
        move || -> Result<(Vec<PageProvenance>, Vec<PageSpec>)> {
            layout.create_dirs()?;
            let prior = Provenance::load(&layout.manuscript_dir)?;
            let (mut have, mut todo) = (Vec::new(), Vec::new());
            for spec in specs {
                match provenance::existing(&layout, prior.as_ref(), &spec)? {
                    Some(record) => have.push(record),
                    None => todo.push(spec),
                }
            }
            Ok((have, todo))
        }
    })
    .await??;
    let mut report = ImportReport { skipped: records.len() as u32, ..Default::default() };

    let mut outcomes: Vec<(PageSpec, std::result::Result<FileFacts, String>)> =
        futures_util::stream::iter(todo)
            .map(|spec| {
                let layout = &layout;
                async move {
                    let outcome = fetch_page(http, layout, &spec, retry).await;
                    (spec, outcome)
                }
            })
            .buffer_unordered(CONCURRENT_DOWNLOADS)
            .collect()
            .await;
    outcomes.sort_by_key(|(spec, _)| spec.order);
    for (spec, outcome) in outcomes {
        match outcome {
            Ok(facts) => {
                report.downloaded += 1;
                records.push(provenance::record(&spec, &facts, now_ms()));
            }
            Err(reason) => report.failed.push((spec.page, reason)),
        }
    }

    let manuscript = Manuscript {
        slug: slug.to_string(),
        title: if parsed.title.is_empty() { slug.to_string() } else { parsed.title },
        // A manifest read from a file is recorded by the file's name, a URL as it is.
        source: Source::Iiif {
            manifest_url: if manifest_from.starts_with("http://") || manifest_from.starts_with("https://") {
                manifest_from
            } else {
                ws_core::path_basename(&manifest_from)
            },
        },
        license: parsed.license,
        imported_ms,
    };
    let store = store.clone();
    blocking(move || provenance::commit(&store, &layout, &manuscript, Some(manifest), records)).await??;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_retry_is_four_tries_doubling_from_two_seconds() {
        let p = RetryPolicy::default();
        assert_eq!(p.retries, 4);
        let delays: Vec<u64> = (0..p.retries).map(|n| p.delay(n).as_secs()).collect();
        assert_eq!(delays, [2, 4, 8, 16]);
    }

    #[tokio::test]
    async fn permanent_failures_are_not_retried() {
        let quick = RetryPolicy { retries: 4, base_delay: Duration::from_millis(1) };
        let mut calls = 0;
        let r: std::result::Result<(), String> = with_retry(quick, || {
            calls += 1;
            async { Err(Failure::Permanent("HTTP 404 Not Found".into())) }
        })
        .await;
        assert_eq!((r, calls), (Err("HTTP 404 Not Found".to_string()), 1));

        let mut calls = 0;
        let r: std::result::Result<(), String> = with_retry(quick, || {
            calls += 1;
            async { Err(Failure::Transient("HTTP 503 Service Unavailable".into())) }
        })
        .await;
        assert_eq!(calls, 5);
        assert_eq!(r, Err("HTTP 503 Service Unavailable (after 5 attempts)".to_string()));
    }
}

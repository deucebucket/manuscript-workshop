//! Fetching a canvas's image from its IIIF Image API service at full size.
//!
//! A manifest's image resource is often a preview rendition (`.../full/768,1024/0/default.jpg`)
//! while the service behind it serves the whole image. [`plan`] decides, from the service the
//! manifest names and optionally its `info.json`, which requests to try: the full image in one
//! request, a scaled size when a pixel cap or the server's limits ask for it, or tiles to be
//! stitched when the server will not serve the whole image in one request. [`fetch`] runs the
//! plan through the network policy (every request goes through [`crate::mirror::get`]) and falls
//! back to the manifest's own image URL when the service does not work.
use crate::iiif::{level_of, limits_of, ApiVersion, ImageService};
use crate::mirror::{blocking, download_once, get, with_retry, Failure, Http, RetryPolicy};
use crate::provenance::{self, hex};
use futures_util::StreamExt;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;

/// Longest side, in pixels, of an image requested from a service unless the configuration says
/// otherwise. `0` means no limit.
pub const DEFAULT_MAX_PX: u32 = 12_000;
/// Largest `info.json` accepted.
const MAX_INFO_BYTES: u64 = 4 << 20;
/// Most tiles stitched for one page.
const MAX_TILES: usize = 4096;
/// Largest image stitched from tiles, in pixels (450 MB at 3 bytes a pixel).
const MAX_STITCH_PIXELS: u64 = 150_000_000;
/// Process-wide memory for canvases being stitched, in MiB, shared by every page in flight.
pub const DEFAULT_STITCH_BUDGET_MIB: u32 = 1024;
/// No image from a service may have more pixels than this, whatever the cap says.
const MAX_FETCHED_PIXELS: u64 = 500_000_000;
/// Most compressed tile bytes one page holds while its tiles are fetched.
const MAX_TILES_BYTES: u64 = 256 << 20;
/// Tiles in flight at once, per page.
const CONCURRENT_TILES: usize = 4;
/// Quality of the JPEG a stitched image is stored as.
const STITCH_QUALITY: u8 = 95;

/// The process-wide memory budget for stitching, in bytes.
///
/// One policy covers everything a tiled page holds in memory:
/// - A tile in flight reserves `w * h * 3 + 64 KiB` (the most a sane compressed tile can be; a tile
///   that streams past it is refused) before its request starts, and shrinks the reservation to the
///   bytes that arrived. Those bytes stay reserved until the tile is stitched.
/// - The canvas reserves `width * height * 3` once all tiles are in, and keeps it until it is gone.
/// - Every reservation waits at most `TileTimeouts::acquire`; a tile request has its own timeout and
///   the whole page a deadline. Any refusal or timeout drops everything the page holds (the
///   reservations are RAII) and the page falls back to the scaled single-image plan.
/// - A page that could not fit even alone (canvas plus one tile) is refused before any request.
/// - A page also holds at most `MAX_TILES_BYTES` of compressed tiles.
pub struct StitchBudget {
    total: u64,
    used: std::sync::Mutex<u64>,
    freed: tokio::sync::Notify,
    peak: std::sync::atomic::AtomicU64,
}

/// Bytes reserved from a [`StitchBudget`], given back when dropped.
pub struct Permit<'a> {
    budget: &'a StitchBudget,
    bytes: u64,
}

impl Permit<'_> {
    /// Keep only `bytes` of the reservation.
    fn shrink_to(&mut self, bytes: u64) {
        if bytes < self.bytes {
            self.budget.release(self.bytes - bytes);
            self.bytes = bytes;
        }
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.budget.release(self.bytes);
    }
}

impl StitchBudget {
    pub fn new(total_mib: u32) -> StitchBudget {
        StitchBudget { total: u64::from(total_mib) << 20, used: Default::default(), freed: Default::default(), peak: Default::default() }
    }

    /// The budget shared by every import in this process.
    pub fn global() -> std::sync::Arc<StitchBudget> {
        static G: std::sync::OnceLock<std::sync::Arc<StitchBudget>> = std::sync::OnceLock::new();
        G.get_or_init(|| std::sync::Arc::new(StitchBudget::new(DEFAULT_STITCH_BUDGET_MIB))).clone()
    }

    /// The most bytes held at once so far.
    pub fn peak_bytes(&self) -> u64 {
        self.peak.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Bytes held now.
    pub fn used_bytes(&self) -> u64 {
        *self.used.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn total_bytes(&self) -> u64 {
        self.total
    }

    fn release(&self, bytes: u64) {
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        *used = used.saturating_sub(bytes);
        drop(used);
        self.freed.notify_waiters();
    }

    fn try_take(&self, bytes: u64) -> bool {
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        if *used + bytes > self.total {
            return false;
        }
        *used += bytes;
        self.peak.fetch_max(*used, std::sync::atomic::Ordering::SeqCst);
        true
    }

    /// Wait for `bytes` (callers bound the wait with a timeout). More than the whole budget is refused.
    async fn acquire(&self, bytes: u64) -> Result<Permit<'_>, String> {
        if bytes > self.total {
            return Err(format!("{bytes} bytes of stitching memory were asked for; the budget is {}", self.total));
        }
        loop {
            let notified = self.freed.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.try_take(bytes) {
                return Ok(Permit { budget: self, bytes });
            }
            notified.await;
        }
    }

    /// Take `mib` of the budget until the guard is dropped (for tests).
    #[doc(hidden)]
    pub async fn hold_for_test(&self, mib: u32) -> Permit<'_> {
        self.acquire(u64::from(mib) << 20).await.expect("within the budget")
    }
}

/// The most a compressed tile of `w` x `h` may be.
fn tile_bound(t: &TileReq) -> u64 {
    u64::from(t.w) * u64::from(t.h) * 3 + (64 << 10)
}

/// Decode a tile or image after its header says it is no larger than `max`, with the decoder's own
/// limits set to match, so a small file cannot make a large allocation.
fn decode_bounded(bytes: &[u8], max: (u32, u32)) -> Result<image::RgbImage, String> {
    let reader = || image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string());
    let (w, h) = reader()?.into_dimensions().map_err(|e| format!("not a decodable image: {e}"))?;
    if w == 0 || h == 0 || w > max.0 || h > max.1 {
        return Err(format!("the image is {w}x{h}, larger than the {}x{} it may be", max.0, max.1));
    }
    let mut r = reader()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max.0);
    limits.max_image_height = Some(max.1);
    limits.max_alloc = Some(u64::from(max.0) * u64::from(max.1) * 8 + (1 << 20));
    r.limits(limits);
    r.decode().map(|i| i.into_rgb8()).map_err(|e| format!("not a decodable image: {e}"))
}

/// Deadlines for stitching a page from tiles.
#[derive(Debug, Clone, Copy)]
pub struct TileTimeouts {
    /// One tile request.
    pub tile: std::time::Duration,
    /// Every tile of a page.
    pub page: std::time::Duration,
    /// Waiting for stitching memory.
    pub acquire: std::time::Duration,
}

impl Default for TileTimeouts {
    fn default() -> Self {
        TileTimeouts {
            tile: std::time::Duration::from_secs(60),
            page: std::time::Duration::from_secs(600),
            acquire: std::time::Duration::from_secs(60),
        }
    }
}

/// What a service's `info.json` says that matters here.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImageInfo {
    pub width: u32,
    pub height: u32,
    pub level: Option<u8>,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub max_area: Option<u64>,
    pub tiles: Vec<TileSpec>,
    pub sizes: Vec<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TileSpec {
    pub width: u32,
    pub height: u32,
    pub scale_factors: Vec<u32>,
}

impl ImageInfo {
    pub fn parse(v: &Value) -> Option<ImageInfo> {
        let num = |x: &Value, k: &str| x.get(k)?.as_u64().and_then(|n| u32::try_from(n).ok());
        let (max_width, max_height, max_area) = limits_of(v);
        let tiles = v
            .get("tiles")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|t| {
                        let width = num(t, "width").filter(|w| *w > 0)?;
                        let height = num(t, "height").filter(|h| *h > 0).unwrap_or(width);
                        let scale_factors = t
                            .get("scaleFactors")
                            .and_then(Value::as_array)
                            .map(|f| f.iter().filter_map(|n| n.as_u64().and_then(|n| u32::try_from(n).ok())).collect())
                            .unwrap_or_default();
                        Some(TileSpec { width, height, scale_factors })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let sizes = v
            .get("sizes")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|s| Some((num(s, "width")?, num(s, "height")?))).collect())
            .unwrap_or_default();
        Some(ImageInfo {
            width: num(v, "width").filter(|w| *w > 0)?,
            height: num(v, "height").filter(|h| *h > 0)?,
            level: level_of(v.get("profile")),
            max_width,
            max_height,
            max_area,
            tiles,
            sizes,
        })
    }
}

/// One tile of a stitched image: where it goes and the request that fetches it.
#[derive(Debug, Clone, PartialEq)]
pub struct TileReq {
    pub url: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// One way to get the image.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    /// One request. `size` is the pixel size it should come back at.
    Single { url: String, size: (u32, u32), capped: bool },
    /// Tiles to be stitched into an image of `size`.
    Tiled { size: (u32, u32), tile: (u32, u32), tiles: Vec<TileReq> },
}

impl Plan {
    fn key(&self) -> String {
        match self {
            Plan::Single { url, .. } => url.clone(),
            Plan::Tiled { size, .. } => format!("tiled-{}x{}", size.0, size.1),
        }
    }
}

/// The plan needs the service's `info.json` (sizes, tiles, limits) to go on.
#[derive(Debug, PartialEq, Eq)]
pub struct NeedInfo;

/// `full` scaled down so its longest side is at most `max_px` (`0`: no limit).
pub fn target_size(full: (u32, u32), max_px: u32) -> (u32, u32) {
    let long = full.0.max(full.1);
    if max_px == 0 || long <= max_px || long == 0 {
        return full;
    }
    let scale = |n: u32| ((u64::from(n) * u64::from(max_px)) / u64::from(long)).max(1) as u32;
    (scale(full.0), scale(full.1))
}

#[derive(Clone, Copy)]
struct Limits {
    w: Option<u32>,
    h: Option<u32>,
    area: Option<u64>,
}

impl Limits {
    fn new(svc: &ImageService, info: Option<&ImageInfo>) -> Limits {
        let w = info.and_then(|i| i.max_width).or(svc.max_width);
        let h = info.and_then(|i| i.max_height).or(svc.max_height);
        // The Image API: maxHeight defaults to maxWidth.
        Limits { w, h: h.or(w), area: info.and_then(|i| i.max_area).or(svc.max_area) }
    }

    fn any(&self) -> bool {
        self.w.is_some() || self.h.is_some() || self.area.is_some()
    }

    fn fits(&self, (w, h): (u32, u32)) -> bool {
        self.w.is_none_or(|m| w <= m) && self.h.is_none_or(|m| h <= m) && self.area.is_none_or(|a| u64::from(w) * u64::from(h) <= a)
    }

    /// The largest size with `size`'s proportions that fits.
    fn shrink(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let mut f: f64 = 1.0;
        if let Some(m) = self.w {
            f = f.min(f64::from(m) / f64::from(w));
        }
        if let Some(m) = self.h {
            f = f.min(f64::from(m) / f64::from(h));
        }
        if let Some(a) = self.area {
            f = f.min((a as f64 / (f64::from(w) * f64::from(h))).sqrt());
        }
        let out = (((f64::from(w) * f).floor() as u32).max(1), ((f64::from(h) * f).floor() as u32).max(1));
        if self.fits(out) { out } else { (out.0.saturating_sub(1).max(1), out.1.saturating_sub(1).max(1)) }
    }
}

/// The request for the whole image at its natural size.
pub fn full_url(svc: &ImageService) -> String {
    match svc.version {
        ApiVersion::V3 => format!("{}/full/max/0/default.jpg", svc.id),
        ApiVersion::V2 => format!("{}/full/full/0/default.jpg", svc.id),
    }
}

/// The request for the whole image scaled to `size`, if the service's level allows it.
fn sized_url(svc: &ImageService, level: Option<u8>, size: (u32, u32), info: Option<&ImageInfo>) -> Option<String> {
    match level {
        Some(2) => Some(format!("{}/full/!{},{}/0/default.jpg", svc.id, size.0, size.1)),
        Some(0) => {
            // Level 0 serves only the sizes it lists.
            let sizes = &info?.sizes;
            let best = sizes.iter().filter(|s| s.0 <= size.0 && s.1 <= size.1).max_by_key(|s| u64::from(s.0) * u64::from(s.1))?;
            Some(format!("{}/full/{},{}/0/default.jpg", svc.id, best.0, best.1))
        }
        // Level 1, or a service that does not say: width-only sizes are level 1.
        _ => Some(format!("{}/full/{},/0/default.jpg", svc.id, size.0)),
    }
}

fn tile_plan(svc: &ImageService, info: &ImageInfo, full: (u32, u32), lim: Limits) -> Option<Plan> {
    let spec = info
        .tiles
        .iter()
        .find(|t| t.scale_factors.is_empty() || t.scale_factors.contains(&1))
        .or(info.tiles.first())?;
    let (mut tw, mut th) = (spec.width, spec.height);
    if lim.any() {
        let fit = lim.shrink((tw, th));
        (tw, th) = fit;
    }
    if tw < 64 || th < 64 || u64::from(full.0) * u64::from(full.1) > MAX_STITCH_PIXELS {
        return None;
    }
    let (cols, rows) = (full.0.div_ceil(tw) as usize, full.1.div_ceil(th) as usize);
    if cols.checked_mul(rows).is_none_or(|n| n > MAX_TILES) {
        return None;
    }
    let mut tiles = Vec::with_capacity(cols * rows);
    for r in 0..rows as u32 {
        for c in 0..cols as u32 {
            let (x, y) = (c * tw, r * th);
            let (w, h) = (tw.min(full.0 - x), th.min(full.1 - y));
            tiles.push(TileReq { url: format!("{}/{x},{y},{w},{h}/{w},/0/default.jpg", svc.id), x, y, w, h });
        }
    }
    Some(Plan::Tiled { size: full, tile: (tw, th), tiles })
}

/// The requests to try, best first, for the image behind `svc`.
///
/// The size asked for is the canvas size (the service's own, from `info`, when known) scaled to
/// `max_px` (`0`: no limit). Without `info` the plan is the single natural-size request unless the
/// manifest declared limits or a size cap needs to be reached by a level the manifest did not state;
/// where `info.json` is needed to go on, `Err(NeedInfo)`.
pub fn plan(svc: &ImageService, info: Option<&ImageInfo>, max_px: u32) -> Result<Vec<Plan>, NeedInfo> {
    let full = info.map(|i| (i.width, i.height)).unwrap_or((svc.width, svc.height));
    if full.0 == 0 || full.1 == 0 {
        // The size is unknown: ask for the natural size and let the server decide.
        return Ok(vec![Plan::Single { url: full_url(svc), size: full, capped: false }]);
    }
    let lim = Limits::new(svc, info);
    let level = info.and_then(|i| i.level).or(svc.level);
    let target = target_size(full, max_px);
    let capped = target != full;
    let mut out = Vec::new();
    if lim.fits(target) {
        if !capped {
            out.push(Plan::Single { url: full_url(svc), size: full, capped: false });
        } else {
            match sized_url(svc, level, target, info) {
                Some(url) => out.push(Plan::Single { url, size: target, capped: true }),
                None if info.is_none() => return Err(NeedInfo),
                None => {}
            }
        }
    } else {
        // The server will not serve the target size in one request.
        if !capped {
            let Some(info) = info else { return Err(NeedInfo) };
            // The size `info.json` gives must be the canvas size the manifest declared (exactly:
            // the Image API does not tie the two together, so a disagreement is not trusted). With
            // no declared size, the service's own is used.
            if svc.width == 0 || svc.height == 0 || (svc.width, svc.height) == (info.width, info.height) {
                out.extend(tile_plan(svc, info, full, lim));
            }
        }
        let fit = lim.shrink(target);
        if let Some(url) = sized_url(svc, level, fit, info) {
            out.push(Plan::Single { url, size: fit, capped: true });
        }
    }
    Ok(out)
}

/// Where a page's bytes really came from, for the provenance record.
#[derive(Debug, Clone, PartialEq)]
pub struct FetchedImage {
    pub url: String,
    /// Why this is not the plain full-size request, when it is not.
    pub note: Option<String>,
}

async fn fetch_limited(http: &Http, url: &str, max: u64) -> Result<Vec<u8>, Failure> {
    let mut resp = get(http, url).await?;
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| Failure::Transient(e.to_string()))? {
        if body.len() as u64 + chunk.len() as u64 > max {
            return Err(Failure::Permanent(format!("larger than {max} bytes")));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn fetch_info(http: &Http, svc: &ImageService, retry: RetryPolicy) -> Result<ImageInfo, String> {
    let url = format!("{}/info.json", svc.id);
    let bytes = with_retry(retry, || fetch_limited(http, &url, MAX_INFO_BYTES)).await.map_err(|e| format!("{url}: {e}"))?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{url}: not JSON: {e}"))?;
    ImageInfo::parse(&v).ok_or_else(|| format!("{url}: no usable width and height"))
}

/// Check that what was written to `part` is an image no larger than `max` (header only: nothing is
/// decoded); a server that answers 200 with an error page has not served one.
async fn check_image(part: &Path, max: (u32, u32)) -> Result<(), String> {
    let part = part.to_path_buf();
    let facts = blocking(move || provenance::inspect(&part)).await.map_err(|e| e.to_string())??;
    if u64::from(facts.width) * u64::from(facts.height) > MAX_FETCHED_PIXELS {
        return Err(format!("the image is {}x{}: more than {MAX_FETCHED_PIXELS} pixels", facts.width, facts.height));
    }
    if facts.width > max.0 || facts.height > max.1 {
        return Err(format!("the image is {}x{}, larger than the {}x{} that was asked for", facts.width, facts.height, max.0, max.1));
    }
    Ok(())
}

/// The largest size an image requested at `size` may come back at. A request for a scaled size is
/// held to it (a pixel of rounding aside). A request for the natural size is held to the pixel cap:
/// a canvas size in a manifest is not always the image's pixel size, so it is not a bound.
fn allowed_size(size: (u32, u32), capped: bool, max_px: u32) -> (u32, u32) {
    if capped {
        return (size.0 + 1, size.1 + 1);
    }
    let side = if max_px == 0 { u32::MAX } else { max_px.saturating_add(1) };
    (side, side)
}

async fn attempt(http: &Http, svc: &ImageService, plan: &Plan, retry: RetryPolicy, part: &Path, full: (u32, u32)) -> Result<(String, FetchedImage), String> {
    match plan {
        Plan::Single { url, size, capped } => {
            let sha = with_retry(retry, || download_once(http, url, part)).await.map_err(|e| format!("{url}: {e}"))?;
            check_image(part, allowed_size(*size, *capped, http.max_px)).await.map_err(|e| format!("{url}: {e}"))?;
            let note = capped.then(|| {
                format!("iiif_max_px: the image is {}x{}, requested at {}x{} ({}px cap)", full.0, full.1, size.0, size.1, http.max_px)
            });
            Ok((sha, FetchedImage { url: url.clone(), note }))
        }
        Plan::Tiled { size, tile, tiles } => {
            let sha = fetch_tiled(http, *size, tiles, retry, part).await?;
            let note = format!(
                "iiif_tiled: the service serves no single request this large; {} tiles of {}x{} stitched into {}x{} and stored as JPEG (quality {STITCH_QUALITY})",
                tiles.len(),
                tile.0,
                tile.1,
                size.0,
                size.1
            );
            Ok((sha, FetchedImage { url: format!("{}/info.json#tiled-{}x{}", svc.id, size.0, size.1), note: Some(note) }))
        }
    }
}

async fn fetch_tiled(http: &Http, size: (u32, u32), tiles: &[TileReq], retry: RetryPolicy, part: &Path) -> Result<String, String> {
    let to = http.timeouts;
    let budget = &*http.stitch;
    let canvas_bytes = u64::from(size.0) * u64::from(size.1) * 3;
    let widest = tiles.iter().map(tile_bound).max().unwrap_or(0);
    if canvas_bytes + widest > budget.total_bytes() {
        return Err(format!("stitching {}x{} needs {} bytes; the budget is {}", size.0, size.1, canvas_bytes + widest, budget.total_bytes()));
    }
    let page_bytes = std::sync::atomic::AtomicU64::new(0);
    // Phase 1, network: each tile's compressed bytes, reserved from the budget as they arrive,
    // under a deadline for the page and one for each request.
    let download = async {
        let mut got: Vec<(&TileReq, Vec<u8>, Permit<'_>)> = Vec::with_capacity(tiles.len());
        let page_bytes = &page_bytes;
        let mut stream = futures_util::stream::iter(tiles)
            .map(|t| async move {
                let bound = tile_bound(t);
                let mut permit = tokio::time::timeout(to.acquire, budget.acquire(bound))
                    .await
                    .map_err(|_| format!("{}: no stitching memory was free within {}s", t.url, to.acquire.as_secs()))??;
                use std::sync::atomic::Ordering::SeqCst;
                let allowance = MAX_TILES_BYTES.saturating_sub(page_bytes.load(SeqCst)).max(1).min(bound);
                let bytes = with_retry(retry, || async {
                    match tokio::time::timeout(to.tile, fetch_limited(http, &t.url, allowance)).await {
                        Ok(r) => r,
                        Err(_) => Err(Failure::Permanent(format!("no answer within {}s", to.tile.as_secs()))),
                    }
                })
                .await
                .map_err(|e| format!("{}: {e}", t.url))?;
                permit.shrink_to(bytes.len() as u64);
                page_bytes.fetch_add(bytes.len() as u64, SeqCst);
                Ok::<_, String>((t, bytes, permit))
            })
            .buffer_unordered(CONCURRENT_TILES);
        while let Some(r) = stream.next().await {
            got.push(r?);
        }
        Ok::<_, String>(got)
    };
    let got = tokio::time::timeout(to.page, download)
        .await
        .map_err(|_| format!("the tiles were not all fetched within {}s", to.page.as_secs()))??;
    // Phase 2: the canvas, from the same budget, held until it is gone (the end of this function).
    let _canvas = tokio::time::timeout(to.acquire, budget.acquire(canvas_bytes))
        .await
        .map_err(|_| format!("no stitching memory was free within {}s", to.acquire.as_secs()))??;
    let mut canvas = image::RgbImage::new(size.0, size.1);
    for (t, bytes, permit) in got {
        let img = decode_bounded(&bytes, (t.w, t.h)).map_err(|e| format!("{}: {e}", t.url))?;
        image::imageops::replace(&mut canvas, &img, i64::from(t.x), i64::from(t.y));
        drop(bytes);
        drop(permit);
    }
    let part = part.to_path_buf();
    blocking(move || -> Result<String, String> {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, STITCH_QUALITY)
            .encode(canvas.as_raw(), canvas.width(), canvas.height(), image::ExtendedColorType::Rgb8)
            .map_err(|e| format!("cannot encode the stitched image: {e}"))?;
        let io = |e: std::io::Error| format!("{}: {e}", part.display());
        let _ = std::fs::remove_file(&part);
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(io)?;
        std::io::Write::write_all(&mut f, &jpeg).map_err(io)?;
        f.sync_all().map_err(io)?;
        Ok(hex(&Sha256::digest(&jpeg)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Fetch the image behind `svc` into `part`: the plan's requests in order, then (when `info.json`
/// has not been read yet) the plan `info.json` allows, then `resource_url`, the image the manifest
/// itself names. Returns the SHA-256 of what was written and where it came from.
pub(crate) async fn fetch(
    http: &Http,
    svc: &ImageService,
    resource_url: &str,
    retry: RetryPolicy,
    part: &Path,
) -> Result<(String, FetchedImage), String> {
    let full = (svc.width, svc.height);
    let max_px = http.max_px;
    let mut failures: Vec<String> = Vec::new();
    let mut tried: HashSet<String> = HashSet::new();
    let mut info_read = false;
    let mut plans = match plan(svc, None, max_px) {
        Ok(p) => p,
        Err(NeedInfo) => {
            info_read = true;
            match fetch_info(http, svc, retry).await {
                Ok(info) => plan(svc, Some(&info), max_px).unwrap_or_default(),
                Err(e) => {
                    failures.push(e);
                    Vec::new()
                }
            }
        }
    };
    loop {
        for p in &plans {
            if !tried.insert(p.key()) {
                continue;
            }
            match attempt(http, svc, p, retry, part, full).await {
                Ok(done) => return Ok(done),
                Err(e) => failures.push(e),
            }
        }
        if info_read {
            break;
        }
        info_read = true;
        match fetch_info(http, svc, retry).await {
            Ok(info) => plans = plan(svc, Some(&info), max_px).unwrap_or_default(),
            Err(e) => {
                failures.push(e);
                break;
            }
        }
    }
    let why = failures.join("; ");
    if tried.contains(resource_url) {
        // The service request was the manifest's own URL: asking again would change nothing.
        return Err(why);
    }
    let sha = with_retry(retry, || download_once(http, resource_url, part))
        .await
        .map_err(|e| format!("{why}; then {resource_url}: {e}"))?;
    let note = format!("iiif_service_unused: the image service at {} gave no image ({why}); the manifest's own image URL was fetched", svc.id);
    Ok((sha, FetchedImage { url: resource_url.to_string(), note: Some(note) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svc(version: ApiVersion, level: Option<u8>, w: u32, h: u32) -> ImageService {
        ImageService {
            id: "https://x.test/iiif/a".into(),
            version,
            level,
            max_width: None,
            max_height: None,
            max_area: None,
            width: w,
            height: h,
        }
    }

    #[test]
    fn natural_size_by_version() {
        let p = plan(&svc(ApiVersion::V3, Some(2), 6200, 8272), None, DEFAULT_MAX_PX).unwrap();
        assert_eq!(p, [Plan::Single { url: "https://x.test/iiif/a/full/max/0/default.jpg".into(), size: (6200, 8272), capped: false }]);
        let p = plan(&svc(ApiVersion::V2, Some(1), 6200, 8272), None, 0).unwrap();
        assert_eq!(p, [Plan::Single { url: "https://x.test/iiif/a/full/full/0/default.jpg".into(), size: (6200, 8272), capped: false }]);
    }

    #[test]
    fn cap_scales_by_level() {
        let l2 = plan(&svc(ApiVersion::V2, Some(2), 6000, 8000), None, 4000).unwrap();
        assert_eq!(l2, [Plan::Single { url: "https://x.test/iiif/a/full/!3000,4000/0/default.jpg".into(), size: (3000, 4000), capped: true }]);
        let l1 = plan(&svc(ApiVersion::V3, Some(1), 6000, 8000), None, 4000).unwrap();
        assert_eq!(l1, [Plan::Single { url: "https://x.test/iiif/a/full/3000,/0/default.jpg".into(), size: (3000, 4000), capped: true }]);
        // Level 0 serves only listed sizes, so `info.json` is needed.
        let s0 = svc(ApiVersion::V2, Some(0), 6000, 8000);
        assert_eq!(plan(&s0, None, 4000), Err(NeedInfo));
        let info = ImageInfo { width: 6000, height: 8000, sizes: vec![(750, 1000), (1500, 2000), (3000, 4000), (6000, 8000)], ..Default::default() };
        let p = plan(&s0, Some(&info), 4000).unwrap();
        assert_eq!(p, [Plan::Single { url: "https://x.test/iiif/a/full/3000,4000/0/default.jpg".into(), size: (3000, 4000), capped: true }]);
    }

    #[test]
    fn declared_limit_below_the_canvas_needs_info_then_tiles() {
        let mut s = svc(ApiVersion::V2, Some(1), 2500, 1100);
        s.max_width = Some(1000);
        assert_eq!(plan(&s, None, DEFAULT_MAX_PX), Err(NeedInfo));
        let info = ImageInfo {
            width: 2500,
            height: 1100,
            tiles: vec![TileSpec { width: 1024, height: 1024, scale_factors: vec![1, 2] }],
            ..Default::default()
        };
        let p = plan(&s, Some(&info), DEFAULT_MAX_PX).unwrap();
        // maxWidth 1000 shrinks the tile to 1000x1000: 3 columns x 2 rows; then the scaled fallback.
        let Plan::Tiled { size, tile, tiles } = &p[0] else { panic!("{p:?}") };
        assert_eq!((*size, *tile, tiles.len()), ((2500, 1100), (1000, 1000), 6));
        assert_eq!(tiles[0].url, "https://x.test/iiif/a/0,0,1000,1000/1000,/0/default.jpg");
        assert_eq!((tiles[5].x, tiles[5].y, tiles[5].w, tiles[5].h), (2000, 1000, 500, 100));
        assert_eq!(p[1], Plan::Single { url: "https://x.test/iiif/a/full/1000,/0/default.jpg".into(), size: (1000, 440), capped: true });
    }

    #[test]
    fn max_area_shrinks_proportionally() {
        let mut s = svc(ApiVersion::V3, Some(2), 4000, 3000);
        s.max_area = Some(1_000_000);
        let info = ImageInfo { width: 4000, height: 3000, ..Default::default() };
        let p = plan(&s, Some(&info), 0).unwrap();
        let Plan::Single { size, capped, .. } = p.last().unwrap() else { panic!() };
        assert!(*capped && u64::from(size.0) * u64::from(size.1) <= 1_000_000 && size.0 > 1100, "{size:?}");
    }

    #[test]
    fn info_parses_v2_and_v3() {
        let v2 = serde_json::json!({"@context": "http://iiif.io/api/image/2/context.json", "width": 100, "height": 50,
            "profile": ["http://iiif.io/api/image/2/level1.json", {"maxWidth": 40}], "tiles": [{"width": 32, "scaleFactors": [1, 2]}],
            "sizes": [{"width": 50, "height": 25}]});
        let i = ImageInfo::parse(&v2).unwrap();
        assert_eq!((i.level, i.max_width, i.tiles[0].height, i.sizes.clone()), (Some(1), Some(40), 32, vec![(50, 25)]));
        let v3 = serde_json::json!({"type": "ImageService3", "width": 100, "height": 50, "profile": "level2", "maxArea": 2000});
        let i = ImageInfo::parse(&v3).unwrap();
        assert_eq!((i.level, i.max_area), (Some(2), Some(2000)));
        assert!(ImageInfo::parse(&serde_json::json!({"width": 0, "height": 5})).is_none());
    }

    #[test]
    fn decode_checks_the_header_before_decoding() {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(4000, 4000, image::Rgb([1, 2, 3])))
            .write_to(&mut out, image::ImageFormat::Jpeg)
            .unwrap();
        let big = out.into_inner();
        let err = decode_bounded(&big, (500, 500)).unwrap_err();
        assert!(err.contains("4000x4000") && err.contains("larger than the 500x500"), "{err}");
        assert!(decode_bounded(&big, (4000, 4000)).is_ok());
        assert!(decode_bounded(b"not an image", (10, 10)).is_err());
    }

    #[test]
    fn target_size_keeps_proportions() {
        assert_eq!(target_size((6200, 8272), 12_000), (6200, 8272));
        assert_eq!(target_size((6200, 8272), 4136), (3100, 4136));
        assert_eq!(target_size((6200, 8272), 0), (6200, 8272));
    }
}

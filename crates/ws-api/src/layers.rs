//! On-demand image layers: alternative renderings of a page image, made by
//! the built-in filter set (`layers_builtin`, in-process) or an external
//! command, and served as IIIF tiles.
//!
//! The external renderer is a program from the config (an argv array, never a shell
//! string). It is run as `<command...> render --image <abs path> --out <dir>`
//! and writes one image per layer and, last, `layers.json`. Nothing from a
//! request reaches the process: the image path comes from the store and the
//! output directory from a name this module builds.
//!
//! Cache layout: `<cache_dir>/<m>/<p>/<version>-<sha8>/` holds the renderer's
//! output, `ready.json` (our completion marker, written last, after the
//! tiles) and `tiles/<layer>/info.json` + the IIIF pyramid. A render happens in
//! a hidden `.work-*` sibling that is renamed into place when complete, so a
//! key directory that exists is a finished one.
//!
//! Two tiers: with `prerender` set in the config, a render first makes only those layers
//! (`--only`, quick) and marks the directory `partial`; `ws layers prerender` does that for every
//! page ahead of time. The full set is rendered when a viewer asks for it (`?full=1`) and then
//! replaces the partial directory.
use crate::error::{ApiError, ApiResult};
use crate::routes_library::{original_path, require_page};
use crate::static_files::{is_plain_segment, serve_under};
use crate::{AppState, LayersConfig};
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderValue};
use axum::response::Response;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path as FsPath, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::process::Command;
use tokio::sync::Semaphore;
use ws_core::{Author, Page};
use ws_library::tiles::{build_pyramid, DEFAULT_TILE};

/// After a failed render the page is not retried for this long.
const COOLDOWN: Duration = Duration::from_secs(60);
/// How long a successful `version` answer is trusted.
const VERSION_TTL: Duration = Duration::from_secs(60);
const VERSION_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_LAYERS: usize = 64;
const MAX_INFO: usize = 2000;
const MAX_LABEL: usize = 120;
const MAX_GROUP: usize = 64;
const MAX_MANIFEST_BYTES: u64 = 1 << 20;
pub(crate) const READY_FILE: &str = "ready.json";
/// A hidden work directory of a page older than this is a crashed render's leftover (a younger
/// one may be another process at work on the page, such as the native app).
const STALE_WORK: Duration = Duration::from_secs(3600);
/// Threads the tile builder may use (the machine is shared).
const TILE_THREADS: usize = 3;
pub(crate) const IIIF_PREFIX: &str = "/iiif-layers";

enum Job {
    Running,
    Failed { error: String, at: Instant },
}

pub(crate) struct LayersHub {
    jobs: Mutex<HashMap<(String, String), Job>>,
    sem: Semaphore,
    version: Mutex<Option<(String, Instant)>>,
}

impl LayersHub {
    pub(crate) fn new(max_concurrent: usize) -> LayersHub {
        LayersHub { jobs: Mutex::default(), sem: Semaphore::new(max_concurrent.max(1)), version: Mutex::default() }
    }
}

// ------------------------------------------------------------- validation

/// A name used as one path component: letters, digits, `_`, `.`, `-`, no
/// leading dot (so never `.`, `..` or a hidden work directory).
fn valid_name(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len())
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// `/iiif-layers/{m}/{p}/{key}/{layer}/{*path}`.
type TileParams = (String, String, String, String, String);

pub(crate) fn valid_layer_id(s: &str) -> bool {
    valid_name(s, 64)
}

pub(crate) fn valid_key(s: &str) -> bool {
    valid_name(s, 80)
}

fn valid_version(s: &str) -> bool {
    valid_name(s, 64)
}

/// `<version>-<first 8 chars of the image sha256>`.
pub(crate) fn cache_key(version: &str, sha256: &str) -> Option<String> {
    let sha8: String = sha256.chars().take(8).collect();
    let key = format!("{version}-{sha8}");
    (valid_version(version) && !sha8.is_empty() && valid_key(&key)).then_some(key)
}

/// Plain text: no control characters other than newline and tab.
fn clean_text(s: &str) -> bool {
    s.chars().all(|c| !c.is_control() || c == '\n' || c == '\t')
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    version: String,
    width: u32,
    height: u32,
    layers: Vec<RawLayer>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLayer {
    id: String,
    label: String,
    group: String,
    info: String,
    file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Layer {
    pub id: String,
    pub label: String,
    pub group: String,
    pub info: String,
    /// The image file in the output directory (`<id>.jpg` or `<id>.png`).
    pub file: String,
}

/// Validate the renderer's `layers.json` against the page. Everything the
/// renderer says is checked before any file it names is opened.
pub(crate) fn parse_manifest(text: &str, version: &str, width: u32, height: u32) -> Result<Vec<Layer>, String> {
    let raw: RawManifest = serde_json::from_str(text).map_err(|e| format!("not the expected shape: {e}"))?;
    if raw.version != version {
        return Err(format!("version {:?} differs from the renderer's {version:?}", raw.version));
    }
    if (raw.width, raw.height) != (width, height) {
        return Err(format!("size {}x{} differs from the page's {width}x{height}", raw.width, raw.height));
    }
    if raw.layers.is_empty() || raw.layers.len() > MAX_LAYERS {
        return Err(format!("{} layers (1-{MAX_LAYERS} allowed)", raw.layers.len()));
    }
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for l in raw.layers {
        if !valid_layer_id(&l.id) {
            return Err(format!("layer id {:?} is not a plain name", l.id));
        }
        if !seen.insert(l.id.clone()) {
            return Err(format!("duplicate layer id {:?}", l.id));
        }
        if l.file != format!("{}.jpg", l.id) && l.file != format!("{}.png", l.id) {
            return Err(format!("layer {:?}: file {:?} must be <id>.jpg or <id>.png", l.id, l.file));
        }
        if l.label.trim().is_empty() || l.label.chars().count() > MAX_LABEL || !clean_text(&l.label) {
            return Err(format!("layer {:?}: bad label", l.id));
        }
        if l.group.trim().is_empty() || l.group.chars().count() > MAX_GROUP || !clean_text(&l.group) {
            return Err(format!("layer {:?}: bad group", l.id));
        }
        if l.info.chars().count() > MAX_INFO || !clean_text(&l.info) {
            return Err(format!("layer {:?}: info over {MAX_INFO} characters or not plain text", l.id));
        }
        out.push(Layer { id: l.id, label: l.label, group: l.group, info: l.info, file: l.file });
    }
    Ok(out)
}

/// The layer's image as a regular file (not a link) that really is inside `dir`.
fn layer_file(dir: &FsPath, layer: &Layer) -> Result<PathBuf, String> {
    let path = dir.join(&layer.file);
    let meta = std::fs::symlink_metadata(&path).map_err(|_| format!("layer {:?}: file missing", layer.id))?;
    if !meta.file_type().is_file() {
        return Err(format!("layer {:?}: file is not a regular file", layer.id));
    }
    let (canon_dir, canon) = (dir.canonicalize(), path.canonicalize());
    match (canon_dir, canon) {
        (Ok(d), Ok(f)) if f.starts_with(&d) => Ok(f),
        _ => Err(format!("layer {:?}: file is outside the output directory", layer.id)),
    }
}

/// `root/<m>/<p>` created and verified to be inside the canonical `root`
/// (a symlink planted in the cache cannot lead the writes elsewhere).
pub(crate) fn page_cache_dir(root: &FsPath, m: &str, p: &str) -> Result<PathBuf, String> {
    if !valid_name(m, 128) || !valid_name(p, 128) {
        return Err("page name is not a plain name".into());
    }
    std::fs::create_dir_all(root).map_err(|e| format!("cache dir: {e}"))?;
    let root = root.canonicalize().map_err(|e| format!("cache dir: {e}"))?;
    let dir = root.join(m).join(p);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cache dir: {e}"))?;
    let dir = dir.canonicalize().map_err(|e| format!("cache dir: {e}"))?;
    if dir != root.join(m).join(p) || !dir.starts_with(&root) {
        return Err("cache directory escapes the cache root".into());
    }
    Ok(dir)
}

// ----------------------------------------------------------------- ready

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Ready {
    pub version: String,
    pub layers: Vec<Layer>,
    /// Only the pre-rendered layers; the full set can still be rendered.
    #[serde(default)]
    pub partial: bool,
    /// Bytes on disk of the rendering (tiles included), for the cache size limit.
    #[serde(default)]
    pub bytes: u64,
}

pub(crate) fn read_ready(key_dir: &FsPath) -> Option<Ready> {
    let meta = std::fs::symlink_metadata(key_dir.join(READY_FILE)).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_MANIFEST_BYTES * 4 {
        return None;
    }
    serde_json::from_slice(&std::fs::read(key_dir.join(READY_FILE)).ok()?).ok()
}

fn layer_views(m: &str, p: &str, key: &str, layers: &[Layer]) -> Vec<Value> {
    layers
        .iter()
        .map(|l| {
            json!({
                "id": l.id, "label": l.label, "group": l.group, "info": l.info,
                "iiif": format!("{IIIF_PREFIX}/{m}/{p}/{key}/{}/info.json", l.id),
            })
        })
        .collect()
}

// --------------------------------------------------------------- process

fn base_command(cfg: &LayersConfig) -> Command {
    let mut cmd = if cfg.nice > 0 {
        let mut c = Command::new("nice");
        c.arg("-n").arg(cfg.nice.to_string()).arg("--").args(&cfg.command);
        c
    } else {
        let mut c = Command::new(&cfg.command[0]);
        c.args(&cfg.command[1..]);
        c
    };
    for var in ["OMP_NUM_THREADS", "OPENBLAS_NUM_THREADS", "MKL_NUM_THREADS", "NUMEXPR_NUM_THREADS"] {
        cmd.env(var, "1");
    }
    cmd.envs(&cfg.env);
    if let Some(dir) = &cfg.workdir {
        cmd.current_dir(dir);
    }
    cmd.stdin(Stdio::null()).kill_on_drop(true);
    cmd
}

/// Wait for `child`, killing it when `limit` passes.
async fn wait_limited(mut child: tokio::process::Child, limit: Duration) -> Result<std::process::ExitStatus, String> {
    match tokio::time::timeout(limit, child.wait()).await {
        Ok(Ok(status)) => Ok(status),
        Ok(Err(e)) => Err(format!("wait: {e}")),
        Err(_) => {
            let _ = child.kill().await;
            Err(format!("timed out after {}s", limit.as_secs()))
        }
    }
}

/// The renderer's version string, cached briefly.
async fn renderer_version(state: &AppState, cfg: &LayersConfig) -> Result<String, String> {
    if cfg.is_builtin() {
        return Ok(crate::layers_builtin::BUILTIN_VERSION.to_string());
    }
    {
        let cached = state.layers.version.lock().unwrap();
        if let Some((v, at)) = cached.as_ref() {
            if at.elapsed() < VERSION_TTL {
                return Ok(v.clone());
            }
        }
    }
    let mut cmd = base_command(cfg);
    cmd.arg("version").stdout(Stdio::piped()).stderr(Stdio::null());
    let child = cmd.spawn().map_err(|e| format!("cannot start renderer: {e}"))?;
    let run = async {
        let out = child.wait_with_output().await.map_err(|e| format!("wait: {e}"))?;
        if !out.status.success() || out.stdout.len() > 256 {
            return Err("version command failed".to_string());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let v = match tokio::time::timeout(VERSION_TIMEOUT, run).await {
        Ok(r) => r?,
        Err(_) => return Err("version command timed out".into()),
    };
    if !valid_version(&v) {
        return Err("renderer version is not a plain name".into());
    }
    *state.layers.version.lock().unwrap() = Some((v.clone(), Instant::now()));
    Ok(v)
}

// ------------------------------------------------------------------ jobs

pub(crate) fn tile_pool() -> &'static rayon::ThreadPool {
    static POOL: OnceLock<rayon::ThreadPool> = OnceLock::new();
    // WS_TILE_THREADS lets a batch (`ws layers prerender`) use fewer threads than the server.
    let n = std::env::var("WS_TILE_THREADS").ok().and_then(|v| v.parse::<usize>().ok()).filter(|n| (1..=16).contains(n)).unwrap_or(TILE_THREADS);
    POOL.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(n).build().expect("tile pool"))
}

/// The layers to render: the configured pre-render set (a partial rendering), or all (None).
fn wanted(cfg: &LayersConfig, full: bool) -> Option<Vec<String>> {
    let ids: Vec<String> = cfg.prerender_ids().into_iter().filter(|x| valid_layer_id(x)).collect();
    (!full && !ids.is_empty()).then_some(ids)
}

pub(crate) fn work_dir_name(key: &str) -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!(".work-{key}-{nanos}")
}

/// Render one page and build its tiles; the finished directory appears at
/// `<page dir>/<key>` only when everything succeeded. The error is the short
/// text shown to the client; details go to the log.
async fn render_page(state: &AppState, cfg: &LayersConfig, page: &Page, version: &str, key: &str, only: Option<Vec<String>>) -> Result<(), String> {
    let _permit = state.layers.sem.acquire().await.map_err(|_| "shutting down".to_string())?;
    if cfg.is_builtin() {
        let (root, library, page) = (state.cfg.layers_cache_dir(), state.cfg.library_dir.clone(), page.clone());
        let limit = Duration::from_secs(cfg.timeout_s);
        return tokio::task::spawn_blocking(move || crate::layers_builtin::render_builtin(&root, &library, &page, only.as_deref(), Some(limit)).map(|_| ()))
            .await
            .map_err(|e| {
                tracing::error!("layers: built-in render task: {e}");
                "render task failed".to_string()
            })?;
    }
    let (m, p) = (page.manuscript.as_str(), page.page.as_str());
    let page_dir = page_cache_dir(&state.cfg.layers_cache_dir(), m, p).map_err(|e| {
        tracing::error!("layers {m}/{p}: {e}");
        "cache directory unusable".to_string()
    })?;
    let key_dir = page_dir.join(key);
    match read_ready(&key_dir) {
        Some(r) if !r.partial || only.is_some() => return Ok(()),   // nothing more to make
        _ => {}
    }
    sweep_work(&page_dir, STALE_WORK.max(Duration::from_secs(cfg.timeout_s + 60)));
    let work = page_dir.join(work_dir_name(key));
    let result = render_into(state, cfg, page, version, key, &page_dir, &work, only).await;
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

#[allow(clippy::too_many_arguments)]
async fn render_into(
    state: &AppState,
    cfg: &LayersConfig,
    page: &Page,
    version: &str,
    key: &str,
    page_dir: &FsPath,
    work: &FsPath,
    only: Option<Vec<String>>,
) -> Result<(), String> {
    let (m, p) = (page.manuscript.as_str(), page.page.as_str());
    let fail = |what: &str, detail: String| {
        tracing::error!("layers {m}/{p}: {what}: {detail}");
        what.to_string()
    };
    std::fs::create_dir(work).map_err(|e| fail("cannot create work directory", e.to_string()))?;

    // The image path comes from the store, and must be a file inside the library.
    let library = state.cfg.library_dir.canonicalize().map_err(|e| fail("library unavailable", e.to_string()))?;
    let image = original_path(&state.cfg.library_dir, &page.image.rel_path)
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .filter(|p| p.starts_with(&library) && p.is_file())
        .ok_or_else(|| fail("page image unavailable", page.image.rel_path.clone()))?;

    let log = std::fs::File::create(work.join("renderer.log")).map_err(|e| fail("cannot create log", e.to_string()))?;
    let mut cmd = base_command(cfg);
    cmd.arg("render").arg("--image").arg(&image).arg("--out").arg(work);
    if let Some(ids) = &only {
        cmd.arg("--only").arg(ids.join(","));
    }
    let partial = only.is_some();
    cmd.stdout(Stdio::null()).stderr(Stdio::from(log));
    let child = cmd.spawn().map_err(|e| fail("cannot start renderer", e.to_string()))?;
    let started = Instant::now();
    match wait_limited(child, Duration::from_secs(cfg.timeout_s)).await {
        Ok(s) if s.success() => {}
        Ok(s) => {
            let tail = std::fs::read_to_string(work.join("renderer.log")).unwrap_or_default();
            let tail: String = tail.chars().rev().take(600).collect::<Vec<_>>().into_iter().rev().collect();
            return Err(fail("renderer failed", format!("{s}; log tail: {tail}")));
        }
        Err(e) => {
            fail("renderer failed", e.clone());
            return Err(if e.starts_with("timed out") { format!("renderer timed out after {}s", cfg.timeout_s) } else { "renderer failed".into() });
        }
    }
    tracing::info!("layers {m}/{p}: rendered in {:.1}s", started.elapsed().as_secs_f64());

    // layers.json: size-capped, strictly parsed.
    let manifest_path = work.join("layers.json");
    let meta = std::fs::symlink_metadata(&manifest_path).map_err(|_| fail("renderer wrote no layers.json", String::new()))?;
    if !meta.file_type().is_file() || meta.len() > MAX_MANIFEST_BYTES {
        return Err(fail("layers.json is not an ordinary small file", String::new()));
    }
    let text = std::fs::read_to_string(&manifest_path).map_err(|e| fail("layers.json unreadable", e.to_string()))?;
    let layers = parse_manifest(&text, version, page.image.width, page.image.height)
        .map_err(|e| fail("renderer output rejected", e))?;
    for l in &layers {
        layer_file(work, l).map_err(|e| fail("renderer output rejected", e))?;
    }
    if let Some(ids) = &only {
        if let Some(l) = layers.iter().find(|l| !ids.contains(&l.id)) {
            return Err(fail("renderer output rejected", format!("layer {:?} was not asked for", l.id)));
        }
    }

    // Tiles, then the marker, then the rename.
    let (work_b, page_dir_b, key_b) = (work.to_path_buf(), page_dir.to_path_buf(), key.to_string());
    let (mm, pp, ver, dims) = (m.to_string(), p.to_string(), version.to_string(), (page.image.width, page.image.height));
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        for l in &layers {
            let src = layer_file(&work_b, l)?;
            let id_url = format!("{IIIF_PREFIX}/{mm}/{pp}/{key_b}/{}", l.id);
            let out = work_b.join("tiles").join(&l.id);
            let info = tile_pool()
                .install(|| build_pyramid(&src, &out, &id_url, DEFAULT_TILE))
                .map_err(|e| format!("layer {:?}: tiles: {e}", l.id))?;
            if (info.width, info.height) != dims {
                return Err(format!("layer {:?}: image is {}x{}, page is {}x{}", l.id, info.width, info.height, dims.0, dims.1));
            }
        }
        finish_rendering(&work_b, &page_dir_b, &key_b, ver, layers, partial)
    })
    .await
    .map_err(|e| fail("tile task", e.to_string()))?
    .map_err(|e| fail("building tiles failed", e))?;
    Ok(())
}

/// Leftovers of crashed renders of a page (hidden `.work-*` and `.old-*` directories older than
/// `older_than`) are removed.
pub(crate) fn sweep_work(page_dir: &FsPath, older_than: Duration) {
    let Ok(entries) = std::fs::read_dir(page_dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(".work-") || name.starts_with(".old-")) {
            continue;
        }
        let age = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok());
        if age.is_none_or(|a| a >= older_than) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Install a finished rendering: write the marker into `work` (whose `tiles/` are complete),
/// move it to `<page_dir>/<key>` (replacing a partial rendering by a full one) and remove older
/// renderings of the page. Blocking.
pub(crate) fn finish_rendering(work: &FsPath, page_dir: &FsPath, key: &str, version: String, layers: Vec<Layer>, partial: bool) -> Result<(), String> {
    let bytes = dir_bytes(work);
    let ready = serde_json::to_vec(&Ready { version, layers, partial, bytes }).map_err(|e| e.to_string())?;
    let tmp = work.join(".ready.tmp");
    std::fs::write(&tmp, ready).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, work.join(READY_FILE)).map_err(|e| e.to_string())?;
    let final_dir = page_dir.join(key);
    match read_ready(&final_dir) {
        // a full rendering replaces a partial one (moved aside first, so the key never vanishes for long)
        Some(old) if old.partial && !partial => {
            let aside = page_dir.join(format!(".old-{}", work_dir_name(key).trim_start_matches('.')));
            std::fs::rename(&final_dir, &aside).map_err(|e| e.to_string())?;
            std::fs::rename(work, &final_dir).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(&aside);
        }
        Some(_) => {
            let _ = std::fs::remove_dir_all(work);
        }
        None if final_dir.exists() => {
            let _ = std::fs::remove_dir_all(work);
        }
        None => std::fs::rename(work, &final_dir).map_err(|e| e.to_string())?,
    }
    // Older renderings of this page are no longer reachable from the API.
    if let Ok(entries) = std::fs::read_dir(page_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name != key && valid_key(&name) && e.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    Ok(())
}

// ----------------------------------------------------------- cache limit

/// Bytes of the regular files under `dir` (symlinks are not followed).
pub(crate) fn dir_bytes(dir: &FsPath) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map_or(0, |m| m.len()),
                _ => {}
            }
        }
    }
    total
}

/// One finished rendering in the layers cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedRendering {
    pub manuscript: String,
    pub page: String,
    pub key: String,
    pub bytes: u64,
    /// When the rendering was last looked at (or made).
    pub used: std::time::SystemTime,
}

fn is_cache_name(s: &str) -> bool {
    !s.starts_with('.') && valid_name(s, 128)
}

/// Every finished rendering under `root` (`<root>/<m>/<p>/<key>/ready.json`). Cheap: one small
/// file read per page; renderings made before sizes were recorded are measured once.
pub fn cache_usage(root: &FsPath) -> Vec<CachedRendering> {
    let mut out = Vec::new();
    let dirs = |d: &FsPath| -> Vec<(String, PathBuf)> {
        std::fs::read_dir(d)
            .map(|it| it.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect())
            .unwrap_or_default()
    };
    for (m, md) in dirs(root).into_iter().filter(|(n, _)| is_cache_name(n)) {
        for (p, pd) in dirs(&md).into_iter().filter(|(n, _)| is_cache_name(n)) {
            for (key, kd) in dirs(&pd).into_iter().filter(|(n, _)| valid_key(n)) {
                let Some(r) = read_ready(&kd) else { continue };
                let used = std::fs::metadata(kd.join(READY_FILE)).and_then(|x| x.modified()).unwrap_or(std::time::UNIX_EPOCH);
                let bytes = if r.bytes > 0 { r.bytes } else { dir_bytes(&kd) };
                out.push(CachedRendering { manuscript: m.clone(), page: p.clone(), key, bytes, used });
            }
        }
    }
    out
}

/// Note that a rendering was looked at (its `ready.json` time), so the size limit keeps it longest.
pub fn touch_rendering(key_dir: &FsPath) {
    if let Ok(f) = std::fs::OpenOptions::new().append(true).open(key_dir.join(READY_FILE)) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

/// Remove one page's renderings (or, `page` none, a whole manuscript's; both none: everything).
/// Returns the bytes freed.
pub fn clear_cache(root: &FsPath, manuscript: Option<&str>, page: Option<&str>) -> std::io::Result<u64> {
    let mut freed = 0;
    for r in cache_usage(root) {
        if manuscript.is_some_and(|m| m != r.manuscript) || page.is_some_and(|p| p != r.page) {
            continue;
        }
        let dir = root.join(&r.manuscript).join(&r.page).join(&r.key);
        std::fs::remove_dir_all(&dir)?;
        freed += r.bytes;
    }
    Ok(freed)
}

/// Keep the cache under `max_bytes`: remove the renderings looked at longest ago, never the one
/// at `keep` (`(m, p)`, the page just rendered). Returns (renderings removed, bytes freed).
pub fn enforce_cache_limit(root: &FsPath, max_bytes: u64, keep: Option<(&str, &str)>) -> (usize, u64) {
    let mut all = cache_usage(root);
    let mut total: u64 = all.iter().map(|r| r.bytes).sum();
    if total <= max_bytes {
        return (0, 0);
    }
    all.sort_by_key(|r| r.used);
    let (mut n, mut freed) = (0, 0);
    for r in all {
        if total <= max_bytes {
            break;
        }
        if keep.is_some_and(|(m, p)| m == r.manuscript && p == r.page) {
            continue;
        }
        if std::fs::remove_dir_all(root.join(&r.manuscript).join(&r.page).join(&r.key)).is_ok() {
            total = total.saturating_sub(r.bytes);
            freed += r.bytes;
            n += 1;
        }
    }
    if n > 0 {
        tracing::info!("layers cache: removed {n} renderings ({} MB) to stay under {} MB", freed >> 20, max_bytes >> 20);
    }
    (n, freed)
}

/// Run a job to the end, record the outcome, announce success.
async fn run_job(state: AppState, cfg: LayersConfig, page: Page, version: String, key: String, full: bool) {
    let id = (page.manuscript.clone(), page.page.clone());
    let outcome = render_page(&state, &cfg, &page, &version, &key, wanted(&cfg, full)).await;
    match outcome {
        Ok(()) => {
            state.layers.jobs.lock().unwrap().remove(&id);
            if let Some(max) = cfg.max_cache_bytes() {
                let (root, (m, p)) = (state.cfg.layers_cache_dir(), id.clone());
                let _ = tokio::task::spawn_blocking(move || enforce_cache_limit(&root, max, Some((&m, &p)))).await;
            }
            let store = state.store.clone();
            let payload = json!({ "manuscript": id.0, "page": id.1, "version": version, "key": key });
            let ev = tokio::task::spawn_blocking(move || store.append_event(&Author::Agent("layers".into()), "layers.ready", payload)).await;
            if let Ok(Ok(ev)) = ev {
                let _ = state.bus.send(ev);
            }
        }
        Err(error) => {
            state.layers.jobs.lock().unwrap().insert(id, Job::Failed { error, at: Instant::now() });
        }
    }
}

/// What `prerender_page` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Prerendered {
    /// A rendering for the current version already exists (partial or full).
    Present,
    Rendered,
}

/// Render the configured pre-render layers of one page and tile them, unless a rendering for the
/// current renderer version is already there (`ws layers prerender`; resumable by design).
pub async fn prerender_page(state: &AppState, m: &str, p: &str) -> Result<Prerendered, String> {
    let cfg = state.layers_cfg().ok_or("image layers are turned off ([layers] builtin = false and no command)")?;
    if cfg.prerender_ids().is_empty() {
        return Err("[layers] prerender is empty: nothing to pre-render".into());
    }
    let page = state.store.get_page(m, p).map_err(|e| e.to_string())?.ok_or("no such page")?;
    let version = renderer_version(state, &cfg).await?;
    let key = cache_key(&version, &page.image.sha256).ok_or("no cache key for this page")?;
    let key_dir = state.cfg.layers_cache_dir().join(m).join(p).join(&key);
    if read_ready(&key_dir).is_some() {
        return Ok(Prerendered::Present);
    }
    render_page(state, &cfg, &page, &version, &key, wanted(&cfg, false)).await?;
    Ok(Prerendered::Rendered)
}

// ---------------------------------------------------------------- routes

#[derive(Debug, Deserialize)]
pub(crate) struct LayersQuery {
    render: Option<String>,
    /// `1`: render the full set when only the pre-rendered layers exist.
    full: Option<String>,
}

fn reply(status: &str, version: Option<&str>, layers: Vec<Value>, extra: Option<(&str, Value)>) -> Json<Value> {
    let mut v = json!({ "status": status, "version": version, "layers": layers });
    if let Some((k, x)) = extra {
        v[k] = x;
    }
    Json(v)
}

/// `GET /api/manuscripts/{m}/pages/{p}/layers[?render=0]`
pub(crate) async fn get_layers(
    State(state): State<AppState>,
    Path((m, p)): Path<(String, String)>,
    Query(q): Query<LayersQuery>,
) -> ApiResult<Json<Value>> {
    let page = require_page(&state.store, &m, &p).await?;
    let Some(cfg) = state.layers_cfg() else {
        return Ok(reply("disabled", None, vec![], None));
    };
    if !valid_name(&m, 128) || !valid_name(&p, 128) {
        return Err(ApiError::not_found("no such page"));
    }
    let version = match renderer_version(&state, &cfg).await {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("layers {m}/{p}: {e}");
            return Ok(reply("failed", None, vec![], Some(("error", json!("renderer unavailable")))));
        }
    };
    let Some(key) = cache_key(&version, &page.image.sha256) else {
        tracing::error!("layers {m}/{p}: no usable cache key for version {version:?} sha {:?}", page.image.sha256);
        return Ok(reply("failed", Some(&version), vec![], Some(("error", json!("no cache key for this page")))));
    };
    let key_dir = state.cfg.layers_cache_dir().join(&m).join(&p).join(&key);
    let want_full = q.full.as_deref() == Some("1");
    let id = (m.clone(), p.clone());
    // A partial rendering is served at once; the full set is made only when asked for.
    let ready = |dir: &FsPath, running: bool| {
        read_ready(dir).map(|r| {
            let mut v = reply("ready", Some(&version), layer_views(&m, &p, &key, &r.layers), None);
            if r.partial {
                v.0["partial"] = json!(true);
                v.0["running"] = json!(running);
            }
            v
        })
    };
    if let Some(r) = read_ready(&key_dir) {
        touch_rendering(&key_dir);
        if !(r.partial && want_full) {
            return Ok(ready(&key_dir, matches!(state.layers.jobs.lock().unwrap().get(&id), Some(Job::Running))).expect("ready"));
        }
        // partial, and the full set is wanted: start it (or report it running), still serving the partial layers
        let start = {
            let mut jobs = state.layers.jobs.lock().unwrap();
            match jobs.get(&id) {
                Some(Job::Running) => false,
                Some(Job::Failed { error, at }) if at.elapsed() < COOLDOWN => {
                    let retry = COOLDOWN.saturating_sub(at.elapsed()).as_secs();
                    let mut v = ready(&key_dir, false).expect("ready");
                    v.0["error"] = json!(error);
                    return Ok(v.tap_retry(retry));
                }
                _ => {
                    jobs.insert(id.clone(), Job::Running);
                    true
                }
            }
        };
        if start {
            tokio::spawn(run_job(state.clone(), cfg, page, version.clone(), key.clone(), true));
        }
        return Ok(ready(&key_dir, true).unwrap_or_else(|| reply("pending", Some(&version), vec![], Some(("running", json!(true))))));
    }
    let render = q.render.as_deref() != Some("0");
    let start = {
        let mut jobs = state.layers.jobs.lock().unwrap();
        // A job may have finished since the check above.
        if let Some(r) = ready(&key_dir, false) {
            return Ok(r);
        }
        match jobs.get(&id) {
            Some(Job::Running) => false,
            Some(Job::Failed { error, at }) if at.elapsed() < COOLDOWN || !render => {
                let retry = COOLDOWN.saturating_sub(at.elapsed()).as_secs();
                return Ok(reply("failed", Some(&version), vec![], Some(("error", json!(error)))).tap_retry(retry));
            }
            _ if !render => return Ok(reply("pending", Some(&version), vec![], Some(("running", json!(false))))),
            _ => {
                jobs.insert(id, Job::Running);
                true
            }
        }
    };
    if start {
        tokio::spawn(run_job(state.clone(), cfg, page, version.clone(), key, want_full));
    }
    Ok(reply("pending", Some(&version), vec![], Some(("running", json!(true)))))
}

trait TapRetry {
    fn tap_retry(self, secs: u64) -> Self;
}
impl TapRetry for Json<Value> {
    fn tap_retry(mut self, secs: u64) -> Self {
        self.0["retry_after_s"] = json!(secs);
        self
    }
}

/// `GET /iiif-layers/{m}/{p}/{key}/{layer}/{*path}`: `info.json` or a tile
/// of a finished rendering, held to [`serve_under`] like `/iiif`.
pub(crate) async fn tile(
    State(state): State<AppState>,
    params: Result<Path<TileParams>, PathRejection>,
    req: Request,
) -> ApiResult<Response> {
    let not_found = || ApiError::not_found("no such tile");
    let Path((m, p, key, layer, rest)) = params.map_err(|_| not_found())?;
    if !state.cfg.layers_enabled()
        || !is_plain_segment(&m)
        || !is_plain_segment(&p)
        || !valid_key(&key)
        || !valid_layer_id(&layer)
        || !(rest == "info.json" || rest.ends_with(".jpg"))
    {
        return Err(not_found());
    }
    require_page(&state.store, &m, &p).await.map_err(|_| not_found())?;
    let key_dir = state.cfg.layers_cache_dir().join(&m).join(&p).join(&key);
    if read_ready(&key_dir).is_none() {
        return Err(not_found());
    }
    let root = key_dir.join("tiles").join(&layer);
    let mut res = serve_under(&root, &rest, req).await.ok_or_else(not_found)?;
    let ctype = if rest == "info.json" { "application/json" } else { "image/jpeg" };
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=300"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(layers: &str) -> String {
        format!(r#"{{"version":"v1","width":100,"height":50,"layers":[{layers}]}}"#)
    }
    const L1: &str = r#"{"id":"a","label":"A","group":"g","info":"i","file":"a.jpg"}"#;

    #[test]
    fn names() {
        for ok in ["a", "lab_L", "v1-abcd1234", "x.y-z_9"] {
            assert!(valid_layer_id(ok) && valid_key(ok), "{ok}");
        }
        for bad in ["", ".", "..", ".hidden", "a/b", "a\\b", "a b", "a%2e", "é", "a\0", &"x".repeat(65)] {
            assert!(!valid_layer_id(bad), "{bad:?}");
        }
        assert!(valid_key(&"x".repeat(80)) && !valid_key(&"x".repeat(81)));
        assert!(!valid_key("..") && !valid_key(".work-x"));
    }

    #[test]
    fn keys() {
        assert_eq!(cache_key("filters-v1", "0123456789abcdef").as_deref(), Some("filters-v1-01234567"));
        assert_eq!(cache_key("v", "ab").as_deref(), Some("v-ab"));
        assert!(cache_key("../x", "abcdef12").is_none());
        assert!(cache_key("v", "").is_none());
        assert!(cache_key("v", "zz/zz/zz/").is_none());
    }

    #[test]
    fn manifest_accepts_valid() {
        let l = parse_manifest(&manifest(L1), "v1", 100, 50).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].file, "a.jpg");
        let two = format!(r#"{L1},{{"id":"b","label":"B","group":"g","info":"","file":"b.png"}}"#);
        assert_eq!(parse_manifest(&manifest(&two), "v1", 100, 50).unwrap().len(), 2);
    }

    #[test]
    fn manifest_rejects() {
        let ok = |m: &str| parse_manifest(m, "v1", 100, 50);
        assert!(ok(&manifest(L1)).is_ok());
        assert!(parse_manifest(&manifest(L1), "v2", 100, 50).is_err(), "version");
        assert!(parse_manifest(&manifest(L1), "v1", 100, 51).is_err(), "size");
        assert!(ok(&manifest("")).is_err(), "no layers");
        assert!(ok("not json").is_err());
        assert!(ok(&manifest(&L1.replace(r#""file":"a.jpg""#, r#""file":"a.jpg","extra":1"#))).is_err(), "unknown field");
        assert!(ok(r#"{"version":"v1","width":100,"height":50,"layers":[],"x":1}"#).is_err(), "unknown top field");
        for file in ["../a.jpg", "/etc/passwd", "a.gif", "sub/a.jpg", "b.jpg", "a.jpg.png", "A.jpg"] {
            assert!(ok(&manifest(&L1.replace("a.jpg", file))).is_err(), "{file}");
        }
        for id in ["..", "a/b", ".a", ""] {
            let l = format!(r#"{{"id":"{id}","label":"A","group":"g","info":"i","file":"{id}.jpg"}}"#);
            assert!(ok(&manifest(&l)).is_err(), "{id:?}");
        }
        assert!(ok(&manifest(&format!("{L1},{L1}"))).is_err(), "duplicate");
        let long = L1.replace(r#""info":"i""#, &format!(r#""info":"{}""#, "x".repeat(2001)));
        assert!(ok(&manifest(&long)).is_err(), "info too long");
        let edge = L1.replace(r#""info":"i""#, &format!(r#""info":"{}""#, "x".repeat(2000)));
        assert!(ok(&manifest(&edge)).is_ok());
        let many: Vec<String> = (0..65)
            .map(|i| format!(r#"{{"id":"l{i}","label":"L","group":"g","info":"","file":"l{i}.jpg"}}"#))
            .collect();
        assert!(ok(&manifest(&many.join(","))).is_err(), "65 layers");
        assert!(ok(&manifest(&many[..64].join(","))).is_ok(), "64 layers");
        assert!(ok(&manifest(&L1.replace(r#""label":"A""#, r#""label":"  ""#))).is_err(), "blank label");
        assert!(ok(&manifest(&L1.replace(r#""group":"g""#, r#""group":"g\u0000""#))).is_err(), "control char");
    }

    #[test]
    fn layer_files_stay_inside() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let work = root.join("work");
        std::fs::create_dir(&work).unwrap();
        std::fs::write(work.join("a.jpg"), b"x").unwrap();
        std::fs::write(root.join("secret.jpg"), b"x").unwrap();
        std::os::unix::fs::symlink(root.join("secret.jpg"), work.join("b.jpg")).unwrap();
        std::fs::create_dir(work.join("c.jpg")).unwrap();
        let mk = |id: &str| Layer { id: id.into(), label: "l".into(), group: "g".into(), info: "".into(), file: format!("{id}.jpg") };
        assert!(layer_file(&work, &mk("a")).is_ok());
        assert!(layer_file(&work, &mk("b")).is_err(), "symlink");
        assert!(layer_file(&work, &mk("c")).is_err(), "directory");
        assert!(layer_file(&work, &mk("missing")).is_err());
        let escape = Layer { file: "../secret.jpg".into(), ..mk("a") };
        assert!(layer_file(&work, &escape).is_err(), "..");
        let absolute = Layer { file: root.join("secret.jpg").to_string_lossy().into_owned(), ..mk("a") };
        assert!(layer_file(&work, &absolute).is_err(), "absolute");
    }

    #[test]
    fn page_cache_dir_refuses_symlink_escape() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let cache = root.join("cache");
        std::fs::create_dir_all(&cache).unwrap();
        let ok = page_cache_dir(&cache, "ms", "f1r").unwrap();
        assert!(ok.starts_with(&cache));
        let outside = root.join("outside");
        std::fs::create_dir(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, cache.join("evil")).unwrap();
        assert!(page_cache_dir(&cache, "evil", "f1r").is_err());
        for bad in ["..", ".", "a/b", ".x", ""] {
            assert!(page_cache_dir(&cache, bad, "p").is_err(), "{bad:?}");
            assert!(page_cache_dir(&cache, "m", bad).is_err(), "{bad:?}");
        }
    }
}

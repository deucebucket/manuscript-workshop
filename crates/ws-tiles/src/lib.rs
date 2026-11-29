//! The shared tile cache: one place that knows where every tile pyramid lives, what version it
//! is, and how to get a tile's bytes fast. The HTTP server and the native app both use it, so a
//! pyramid built or read by one is reused by the other.
//!
//! - Pyramids are identified by content: originals by the image sha256 (checked against the
//!   `source.sha256` marker `ws tiles` writes), layer renderings by their `<version>-<sha8>` key.
//!   A new image therefore means a new version, which is why versioned URLs can be cached forever.
//! - Tile bytes are kept in a memory LRU bounded by bytes in front of the files.
//! - A missing or stale pyramid of an original is built from the mirrored image on first need
//!   ([`TileCache::ensure_original`]); the source library is never contacted here.
//! - [`TileCache::prefetch`] warms the coarse levels of pages the viewer is likely to open next on
//!   one low-priority background thread.
mod lru;
mod pyramid;

pub use pyramid::{is_tile_rel, PyramidInfo, PyramidKey, Source};

use lru::ByteLru;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use ws_core::Page;

/// Default memory budget for tile bytes.
pub const DEFAULT_MEMORY_BUDGET: usize = 128 << 20;
/// Coarse levels warmed by prefetch: up to this many pixels on the longer side.
pub const PREFETCH_SIDE: u32 = 2048;
/// Hex digits of the image sha256 used as the version of an original's pyramid.
pub const VERSION_DIGITS: usize = 12;
/// Written beside `info.json` by `ws tiles`: the sha256 of the image the pyramid was built from.
pub const SOURCE_SHA_FILE: &str = "source.sha256";
/// Prefetch requests queued at most; older ones are dropped (the viewer has moved on).
const PREFETCH_QUEUE: usize = 16;
/// How long a checked `source.sha256` marker is trusted before it is read again (another process,
/// `ws tiles`, may rebuild a pyramid in place).
const RECHECK: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum TileError {
    #[error("no tiles for {0}")]
    Missing(String),
    #[error("tiles of {0} were built from another image")]
    Stale(String),
    #[error("no such tile")]
    NoTile,
    #[error("{0}")]
    Bad(String),
    #[error("{0}: {1}")]
    Io(PathBuf, std::io::Error),
    #[error("building tiles: {0}")]
    Build(String),
}
pub type Result<T> = std::result::Result<T, TileError>;

type TileKey = (Arc<PyramidKey>, String);

struct Inner {
    library_dir: PathBuf,
    layers_dir: PathBuf,
    lru: Mutex<ByteLru<TileKey>>,
    infos: Mutex<HashMap<PyramidKey, (Arc<PyramidInfo>, Instant)>>,
    stats: Mutex<CacheStats>,
    prefetch: (Mutex<VecDeque<Arc<PyramidInfo>>>, Condvar),
    build_lock: Mutex<HashSet<(String, String)>>,
}

/// Hit and miss counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub prefetched: u64,
}

/// Cheap to clone; all clones share one cache.
#[derive(Clone)]
pub struct TileCache {
    inner: Arc<Inner>,
}

impl TileCache {
    /// `library_dir` holds `manuscripts/<m>/tiles/<p>/`; `layers_dir` the image-layer renderings.
    pub fn new(library_dir: impl Into<PathBuf>, layers_dir: impl Into<PathBuf>, memory_budget: usize) -> TileCache {
        let inner = Arc::new(Inner {
            library_dir: library_dir.into(),
            layers_dir: layers_dir.into(),
            lru: Mutex::new(ByteLru::new(memory_budget)),
            infos: Mutex::default(),
            stats: Mutex::default(),
            prefetch: (Mutex::default(), Condvar::new()),
            build_lock: Mutex::default(),
        });
        let weak = Arc::downgrade(&inner);
        std::thread::Builder::new()
            .name("ws-tiles-prefetch".into())
            .spawn(move || prefetch_worker(weak))
            .expect("prefetch thread");
        TileCache { inner }
    }

    pub fn stats(&self) -> CacheStats {
        *lock(&self.inner.stats)
    }

    /// Bytes of tiles held in memory.
    pub fn memory_bytes(&self) -> usize {
        lock(&self.inner.lru).bytes()
    }

    /// The version string of an original's pyramid for `page`.
    pub fn original_version(page: &Page) -> String {
        page.image.sha256.chars().take(VERSION_DIGITS).collect()
    }

    fn original_dir(&self, page: &Page) -> PathBuf {
        self.inner.library_dir.join("manuscripts").join(&page.manuscript).join("tiles").join(&page.page)
    }

    /// The pyramid of the page image, if it exists and was built from the page's current image.
    pub fn original(&self, page: &Page) -> Result<Arc<PyramidInfo>> {
        let key = PyramidKey {
            manuscript: page.manuscript.clone(),
            page: page.page.clone(),
            source: Source::Original,
            version: Self::original_version(page),
        };
        let dir = self.original_dir(page);
        let what = format!("{}/{}", page.manuscript, page.page);
        let memo = lock(&self.inner.infos).get(&key).cloned();
        if let Some((info, checked)) = memo {
            if checked.elapsed() < RECHECK {
                return Ok(info);
            }
            let built_from = std::fs::read_to_string(dir.join(SOURCE_SHA_FILE)).unwrap_or_default();
            if built_from.trim() == page.image.sha256 {
                lock(&self.inner.infos).insert(key, (info.clone(), Instant::now()));
                return Ok(info);
            }
            lock(&self.inner.infos).remove(&key);
            return Err(TileError::Stale(what));
        }
        let info_text = match std::fs::read_to_string(dir.join("info.json")) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(TileError::Missing(what)),
            Err(e) => return Err(TileError::Io(dir.join("info.json"), e)),
        };
        let built_from = std::fs::read_to_string(dir.join(SOURCE_SHA_FILE)).unwrap_or_default();
        if built_from.trim() != page.image.sha256 {
            return Err(TileError::Stale(what));
        }
        let info = PyramidInfo::parse(key.clone(), dir, &info_text).map_err(TileError::Bad)?;
        if (info.width, info.height) != (page.image.width, page.image.height) {
            return Err(TileError::Stale(what));
        }
        let info = Arc::new(info);
        lock(&self.inner.infos).insert(key, (info.clone(), Instant::now()));
        Ok(info)
    }

    /// The pyramid of an original by its version, from memory only (no store or disk access):
    /// what a tile request needs once [`Self::original`] has seen the page recently.
    pub fn original_cached(&self, manuscript: &str, page: &str, version: &str) -> Option<Arc<PyramidInfo>> {
        let key = PyramidKey { manuscript: manuscript.into(), page: page.into(), source: Source::Original, version: version.into() };
        let infos = lock(&self.inner.infos);
        infos.get(&key).filter(|(_, at)| at.elapsed() < RECHECK).map(|(i, _)| i.clone())
    }

    /// Like [`Self::original`], building the pyramid from the mirrored image first when it is
    /// missing or stale. Blocking (seconds for a large page); call it off any UI or async thread.
    /// `id_url` is the `@id` written into `info.json` (the server's `/iiif/<m>/<p>`).
    pub fn ensure_original(&self, page: &Page, id_url: &str) -> Result<Arc<PyramidInfo>> {
        match self.original(page) {
            Err(TileError::Missing(_) | TileError::Stale(_)) => {}
            other => return other,
        }
        let id = (page.manuscript.clone(), page.page.clone());
        // One build per page at a time; a second caller waits by polling the result.
        loop {
            if lock(&self.inner.build_lock).insert(id.clone()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            if let Ok(i) = self.original(page) {
                return Ok(i);
            }
        }
        let result = (|| {
            if let Ok(i) = self.original(page) {
                return Ok(i);
            }
            let rel = Path::new(&page.image.rel_path);
            if page.image.rel_path.is_empty() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
                return Err(TileError::Bad("page image path leaves the library".into()));
            }
            let src = self.inner.library_dir.join(rel);
            if !src.is_file() {
                return Err(TileError::Missing(format!(
                    "{}/{}: the original image is not mirrored; resume the import to fetch it",
                    page.manuscript, page.page
                )));
            }
            let dir = self.original_dir(page);
            let _ = std::fs::remove_file(dir.join(SOURCE_SHA_FILE));
            // Forget every version of this page: its directory is about to be rewritten.
            lock(&self.inner.infos).retain(|k, _| !(k.source == Source::Original && k.manuscript == page.manuscript && k.page == page.page));
            ws_library::tiles::build_pyramid(&src, &dir, id_url, ws_library::tiles::DEFAULT_TILE).map_err(|e| TileError::Build(e.to_string()))?;
            std::fs::write(dir.join(SOURCE_SHA_FILE), &page.image.sha256).map_err(|e| TileError::Io(dir.join(SOURCE_SHA_FILE), e))?;
            self.original(page)
        })();
        lock(&self.inner.build_lock).remove(&id);
        result
    }

    /// One layer of a finished image-layer rendering (`key` is `<version>-<sha8>`; the caller
    /// checks the rendering is complete). The version is the key itself.
    pub fn layer(&self, manuscript: &str, page: &str, key: &str, layer: &str) -> Result<Arc<PyramidInfo>> {
        let plain = |s: &str| !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
        if ![manuscript, page, key, layer].iter().all(|s| plain(s)) {
            return Err(TileError::Bad("not a plain name".into()));
        }
        let pk = PyramidKey {
            manuscript: manuscript.into(),
            page: page.into(),
            source: Source::Layer { key: key.into(), layer: layer.into() },
            version: key.into(),
        };
        if let Some((i, _)) = lock(&self.inner.infos).get(&pk) {
            return Ok(i.clone());
        }
        let dir = self.inner.layers_dir.join(manuscript).join(page).join(key).join("tiles").join(layer);
        let text = std::fs::read_to_string(dir.join("info.json")).map_err(|_| TileError::Missing(format!("{manuscript}/{page} layer {layer}")))?;
        let info = Arc::new(PyramidInfo::parse(pk.clone(), dir, &text).map_err(TileError::Bad)?);
        lock(&self.inner.infos).insert(pk, (info.clone(), Instant::now()));
        Ok(info)
    }

    /// The encoded (JPEG) bytes of a tile.
    pub fn tile(&self, info: &Arc<PyramidInfo>, scale: u32, col: u32, row: u32) -> Result<Arc<[u8]>> {
        let rel = info.tile_rel(scale, col, row).ok_or(TileError::NoTile)?;
        self.read(info, rel)
    }

    /// A tile by its path below the pyramid (as in a IIIF URL); only names the builder writes.
    pub fn tile_by_rel(&self, info: &Arc<PyramidInfo>, rel: &str) -> Result<Arc<[u8]>> {
        if !is_tile_rel(rel) {
            return Err(TileError::NoTile);
        }
        self.read(info, rel.to_string())
    }

    fn read(&self, info: &Arc<PyramidInfo>, rel: String) -> Result<Arc<[u8]>> {
        let key: TileKey = (Arc::new(info.key.clone()), rel);
        if let Some(b) = lock(&self.inner.lru).get(&key) {
            lock(&self.inner.stats).hits += 1;
            return Ok(b);
        }
        let path = info.dir.join(&key.1);
        // A tile is a regular file, never a link out of the pyramid.
        match std::fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_file() => {}
            Ok(_) => return Err(TileError::NoTile),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(TileError::NoTile),
            Err(e) => return Err(TileError::Io(path, e)),
        }
        let bytes: Arc<[u8]> = std::fs::read(&path).map_err(|e| TileError::Io(path, e))?.into();
        lock(&self.inner.stats).misses += 1;
        lock(&self.inner.lru).put(key, bytes.clone());
        Ok(bytes)
    }

    /// Warm the coarse levels of these pyramids in the background (newest request first; a long
    /// queue drops its oldest entries).
    pub fn prefetch(&self, pyramids: impl IntoIterator<Item = Arc<PyramidInfo>>) {
        let (q, cv) = &self.inner.prefetch;
        let mut q = lock(q);
        for p in pyramids {
            if !q.iter().any(|x| x.key == p.key) {
                q.push_front(p);
            }
        }
        q.truncate(PREFETCH_QUEUE);
        cv.notify_one();
    }

    /// Warm the coarse levels of one pyramid now, on this thread. Returns the tiles read.
    pub fn warm(&self, info: &Arc<PyramidInfo>) -> usize {
        let mut n = 0;
        for (s, c, r) in info.coarse_tiles(PREFETCH_SIDE) {
            if self.tile(info, s, c, r).is_ok() {
                n += 1;
            }
        }
        n
    }
}

/// Pages around `index` in reading order: next first, then previous, out to `depth` each way.
pub fn neighbours(pages: &[Page], index: usize, depth: usize) -> Vec<&Page> {
    let mut out = Vec::new();
    for d in 1..=depth {
        if let Some(p) = pages.get(index + d) {
            out.push(p);
        }
        if index >= d {
            out.push(&pages[index - d]);
        }
    }
    out
}

fn prefetch_worker(weak: std::sync::Weak<Inner>) {
    loop {
        let Some(inner) = weak.upgrade() else { return };
        let next = {
            let (q, cv) = &inner.prefetch;
            let mut q = lock(q);
            if q.is_empty() {
                // Wake up now and then to notice that the cache was dropped.
                q = cv.wait_timeout(q, Duration::from_secs(2)).map(|(g, _)| g).unwrap_or_else(|e| e.into_inner().0);
            }
            q.pop_front()
        };
        if let Some(info) = next {
            let cache = TileCache { inner };
            let n = cache.warm(&info);
            lock(&cache.inner.stats).prefetched += n as u64;
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

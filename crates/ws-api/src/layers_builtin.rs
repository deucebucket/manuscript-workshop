//! The built-in filter set (`ws-filters`) as an image-layer renderer: in-process, no external
//! program, no network. It writes the same cache layout as an external renderer
//! (`<cache>/<m>/<p>/<version>-<sha8>/ready.json` + `tiles/<layer>/`), built in a hidden work
//! directory and renamed into place, so the server's `/iiif-layers` route, the native app and
//! `ws layers prerender` all read it the same way.
//!
//! Memory: the decoded page (3 bytes per pixel), one filter output (3 bytes per pixel, reused
//! for every filter) and the tile builder's working levels; one filter is rendered and tiled at
//! a time, so the peak does not grow with the number of filters. The work runs on the shared
//! tile pool (a few threads), never on an async runtime thread.
use crate::layers::{cache_key, finish_rendering, page_cache_dir, read_ready, sweep_work, tile_pool, valid_key, work_dir_name, Layer, IIIF_PREFIX};
use crate::routes_library::original_path;
use std::path::Path;
use std::time::{Duration, Instant};
use ws_core::Page;
use ws_library::tiles::{build_pyramid_from_image, decode_source, DEFAULT_TILE};

/// Version string of the built-in set; part of the cache key, so renderings are remade when the
/// algorithms change.
pub const BUILTIN_VERSION: &str = ws_filters::VERSION;

/// Work directories younger than this belong to a render that may still be running.
const STALE_WORK: Duration = Duration::from_secs(3600);

/// One layer of a finished rendering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerMeta {
    pub id: String,
    pub label: String,
    pub group: String,
    pub info: String,
}

/// A finished rendering of a page in the layers cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendering {
    /// `<version>-<sha8>`: the directory, and the pyramid version of its layers.
    pub key: String,
    pub version: String,
    pub layers: Vec<LayerMeta>,
    /// Only the pre-rendered layers.
    pub partial: bool,
}

/// The cache key of the built-in rendering of `page`.
pub fn builtin_key(page: &Page) -> Option<String> {
    cache_key(BUILTIN_VERSION, &page.image.sha256)
}

fn rendering(key: &str, dir: &Path) -> Option<Rendering> {
    let r = read_ready(dir)?;
    let layers = r.layers.into_iter().map(|l| LayerMeta { id: l.id, label: l.label, group: l.group, info: l.info }).collect();
    Some(Rendering { key: key.to_string(), version: r.version, layers, partial: r.partial })
}

/// A finished rendering of page `m`/`p` under `cache_root`: the one named `key`, or (`None`) the
/// newest of any renderer (what an external renderer made, which the native app shows as is).
pub fn cached(cache_root: &Path, m: &str, p: &str, key: Option<&str>) -> Option<Rendering> {
    let page_dir = cache_root.join(m).join(p);
    if let Some(k) = key {
        return valid_key(k).then(|| rendering(k, &page_dir.join(k))).flatten();
    }
    let mut best: Option<(std::time::SystemTime, Rendering)> = None;
    for e in std::fs::read_dir(&page_dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !valid_key(&name) || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(r) = rendering(&name, &e.path()) else { continue };
        let at = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| at > *t) {
            best = Some((at, r));
        }
    }
    best.map(|(_, r)| r)
}

/// Render the built-in filters of `page` into the cache under `cache_root` and tile them,
/// unless a finished rendering is already there. `only`: just these filters (a partial
/// rendering, as `[layers] prerender` asks); unknown ids are skipped. `limit`: give up when the
/// whole render takes longer (checked between filters). Blocking: seconds to a minute for a
/// large page. The error is a short text for a person; details go to the log.
pub fn render_builtin(cache_root: &Path, library_dir: &Path, page: &Page, only: Option<&[String]>, limit: Option<Duration>) -> Result<Rendering, String> {
    let (m, p) = (page.manuscript.as_str(), page.page.as_str());
    let fail = |what: &str, detail: String| {
        tracing::error!("layers {m}/{p}: {what}: {detail}");
        what.to_string()
    };
    let key = builtin_key(page).ok_or_else(|| fail("no cache key for this page", page.image.sha256.clone()))?;
    let page_dir = page_cache_dir(cache_root, m, p).map_err(|e| fail("cache directory unusable", e))?;
    let key_dir = page_dir.join(&key);
    if let Some(r) = rendering(&key, &key_dir) {
        if !r.partial || only.is_some() {
            return Ok(r);
        }
    }
    let ids: Vec<&'static ws_filters::FilterInfo> = match only {
        None => ws_filters::FILTERS.iter().collect(),
        Some(ids) => ws_filters::FILTERS.iter().filter(|f| ids.iter().any(|i| i == f.id)).collect(),
    };
    if ids.is_empty() {
        return Err(fail("none of the pre-render layers is a built-in filter", format!("{only:?}")));
    }
    sweep_work(&page_dir, STALE_WORK);
    let work = page_dir.join(work_dir_name(&key));
    std::fs::create_dir(&work).map_err(|e| fail("cannot create work directory", e.to_string()))?;
    let result = render_into(library_dir, page, &key, &work, &ids, limit).map_err(|(what, detail)| fail(what, detail)).and_then(|layers| {
        finish_rendering(&work, &page_dir, &key, BUILTIN_VERSION.to_string(), layers, only.is_some()).map_err(|e| fail("cannot store the rendering", e))
    });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result?;
    rendering(&key, &key_dir).ok_or_else(|| fail("rendering vanished", key_dir.display().to_string()))
}

type Failure = (&'static str, String);

fn render_into(library_dir: &Path, page: &Page, key: &str, work: &Path, filters: &[&ws_filters::FilterInfo], limit: Option<Duration>) -> Result<Vec<Layer>, Failure> {
    let started = Instant::now();
    // The image path comes from the store, and must be a file inside the library.
    let library = library_dir.canonicalize().map_err(|e| ("library unavailable", e.to_string()))?;
    let image = original_path(library_dir, &page.image.rel_path)
        .ok()
        .and_then(|p| p.canonicalize().ok())
        .filter(|p| p.starts_with(&library) && p.is_file())
        .ok_or_else(|| ("page image unavailable", page.image.rel_path.clone()))?;
    let src = tile_pool().install(|| decode_source(&image)).map_err(|e| ("page image unreadable", e.to_string()))?;
    if src.dimensions() != (page.image.width, page.image.height) {
        let (w, h) = src.dimensions();
        return Err(("page image differs from its record", format!("{w}x{h}, page is {}x{}", page.image.width, page.image.height)));
    }
    let mut out = ws_filters::RgbImage::new(src.width(), src.height());
    let mut layers = Vec::new();
    for f in filters {
        if limit.is_some_and(|l| started.elapsed() > l) {
            return Err(("render timed out", format!("after {:.0}s, before {}", started.elapsed().as_secs_f64(), f.id)));
        }
        let id_url = format!("{IIIF_PREFIX}/{}/{}/{key}/{}", page.manuscript, page.page, f.id);
        let dir = work.join("tiles").join(f.id);
        tile_pool()
            .install(|| {
                ws_filters::apply(f.id, &src, &mut out).map_err(|e| e.to_string())?;
                build_pyramid_from_image(&out, &dir, &id_url, DEFAULT_TILE).map_err(|e| e.to_string())
            })
            .map_err(|e| ("building tiles failed", format!("{}: {e}", f.id)))?;
        layers.push(Layer { id: f.id.into(), label: f.label.into(), group: f.group.into(), info: f.info.into(), file: String::new() });
    }
    tracing::info!("layers {}/{}: {} built-in filters in {:.1}s", page.manuscript, page.page, layers.len(), started.elapsed().as_secs_f64());
    Ok(layers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ws_core::ImageVersion;

    fn setup(w: u32, h: u32) -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf, Page) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (library, cache) = (root.join("library"), root.join("cache"));
        std::fs::create_dir_all(library.join("ms")).unwrap();
        let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x * 3) as u8, (y * 5) as u8, ((x + y) * 2) as u8]));
        img.save(library.join("ms/p1.png")).unwrap();
        let page = Page {
            manuscript: "m".into(),
            page: "p1".into(),
            label: "1".into(),
            order: 1,
            image: ImageVersion { sha256: "0123456789abcdef".into(), width: w, height: h, rel_path: "ms/p1.png".into() },
        };
        (dir, library, cache, page)
    }

    #[test]
    fn renders_every_filter_once_and_reuses_it() {
        let (_d, library, cache, page) = setup(70, 40);
        let r = render_builtin(&cache, &library, &page, None, None).unwrap();
        assert_eq!(r.key, format!("{BUILTIN_VERSION}-01234567"));
        assert!(!r.partial);
        assert_eq!(r.layers.len(), ws_filters::FILTERS.len());
        for l in &r.layers {
            let info = cache.join("m/p1").join(&r.key).join("tiles").join(&l.id).join("info.json");
            let j: serde_json::Value = serde_json::from_slice(&std::fs::read(&info).unwrap()).unwrap();
            assert_eq!((j["width"].as_u64(), j["height"].as_u64()), (Some(70), Some(40)));
            assert_eq!(j["@id"], format!("/iiif-layers/m/p1/{}/{}", r.key, l.id));
        }
        assert_eq!(cached(&cache, "m", "p1", None), Some(r.clone()));
        assert_eq!(cached(&cache, "m", "p1", Some(&r.key)), Some(r.clone()));
        assert_eq!(cached(&cache, "m", "p1", Some("../x")), None);
        // a second call finds it
        assert_eq!(render_builtin(&cache, &library, &page, None, None).unwrap(), r);
        // nothing hidden is left behind
        assert!(std::fs::read_dir(cache.join("m/p1")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')));
    }

    #[test]
    fn partial_then_full() {
        let (_d, library, cache, page) = setup(30, 20);
        let only = vec!["invert".to_string(), "no-such".to_string()];
        let r = render_builtin(&cache, &library, &page, Some(&only), None).unwrap();
        assert!(r.partial);
        assert_eq!(r.layers.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["invert"]);
        let full = render_builtin(&cache, &library, &page, None, None).unwrap();
        assert!(!full.partial && full.layers.len() == ws_filters::FILTERS.len());
        assert!(render_builtin(&cache, &library, &page, Some(&["nope".to_string()]), None).is_ok(), "a full rendering covers any subset");
    }

    #[test]
    fn failures_leave_nothing() {
        let (_d, library, cache, mut page) = setup(30, 20);
        page.image.width = 31;
        assert_eq!(render_builtin(&cache, &library, &page, None, None).unwrap_err(), "page image differs from its record");
        page.image.width = 30;
        page.image.rel_path = "../outside.png".into();
        assert_eq!(render_builtin(&cache, &library, &page, None, None).unwrap_err(), "page image unavailable");
        page.image.rel_path = "ms/p1.png".into();
        assert!(render_builtin(&cache, &library, &page, Some(&["nope".to_string()]), None).is_err());
        assert_eq!(render_builtin(&cache, &library, &page, None, Some(Duration::ZERO)).unwrap_err(), "render timed out");
        assert!(std::fs::read_dir(cache.join("m/p1")).unwrap().next().is_none());
        page.manuscript = "..".into();
        assert!(render_builtin(&cache, &library, &page, None, None).is_err());
    }
}

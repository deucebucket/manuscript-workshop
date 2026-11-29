use std::path::Path;
use ws_core::{ImageVersion, Page};
use ws_tiles::{neighbours, Source, TileCache, TileError};

fn page(lib: &Path, name: &str, w: u32, h: u32, sha: &str) -> Page {
    let rel = format!("manuscripts/ms/source/{name}.png");
    let path = lib.join(&rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 7]));
    img.save(&path).unwrap();
    Page { manuscript: "ms".into(), page: name.into(), label: name.into(), order: 0, image: ImageVersion { sha256: sha.into(), width: w, height: h, rel_path: rel } }
}

#[test]
fn builds_on_first_need_then_reads_from_memory() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("library");
    let p = page(&lib, "p1", 1300, 900, "abcdef0123456789aa");
    let cache = TileCache::new(&lib, dir.path().join("layers"), 1 << 20);
    assert!(matches!(cache.original(&p), Err(TileError::Missing(_))));
    let info = cache.ensure_original(&p, "/iiif/ms/p1").unwrap();
    assert_eq!((info.width, info.height, info.tile), (1300, 900, 512));
    assert_eq!(info.scale_factors, vec![1, 2, 4, 8]);
    assert_eq!(info.key.version, "abcdef012345");
    assert_eq!(info.key.source, Source::Original);
    // a tile read twice: one miss, one hit, same bytes
    let a = cache.tile(&info, 1, 2, 1).unwrap();
    let b = cache.tile_by_rel(&info, "1024,512,276,388/276,/0/default.jpg").unwrap();
    assert_eq!(a, b);
    assert_eq!((cache.stats().misses, cache.stats().hits), (1, 1));
    assert!(image::load_from_memory(&a).unwrap().width() == 276);
    assert!(matches!(cache.tile(&info, 1, 3, 0), Err(TileError::NoTile)));
    assert!(matches!(cache.tile_by_rel(&info, "../../x/0/default.jpg"), Err(TileError::NoTile)));
    // the rewritten info.json carries the versioned id
    let j: serde_json::Value = serde_json::from_str(&info.info_json_with_id("/tiles/ms/p1/abcdef012345")).unwrap();
    assert_eq!(j["@id"], "/tiles/ms/p1/abcdef012345");
    assert_eq!(j["width"], 1300);
}

#[test]
fn a_new_image_makes_the_old_pyramid_stale() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("library");
    let p = page(&lib, "p1", 600, 400, "1111111111111111");
    let cache = TileCache::new(&lib, dir.path().join("layers"), 1 << 20);
    cache.ensure_original(&p, "/iiif/ms/p1").unwrap();
    let mut p2 = p.clone();
    p2.image.sha256 = "2222222222222222".into();
    assert!(matches!(cache.original(&p2), Err(TileError::Stale(_))));
    let info = cache.ensure_original(&p2, "/iiif/ms/p1").unwrap();
    assert_eq!(info.key.version, "222222222222");
    assert!(matches!(cache.original(&p), Err(TileError::Stale(_))), "the first version is gone");
}

#[test]
fn missing_original_is_reported_not_fetched() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("library");
    let mut p = page(&lib, "p1", 100, 100, "33");
    p.image.rel_path = "manuscripts/ms/source/absent.png".into();
    let cache = TileCache::new(&lib, dir.path().join("layers"), 1 << 20);
    let e = cache.ensure_original(&p, "/iiif/ms/p1").unwrap_err().to_string();
    assert!(e.contains("not mirrored"), "{e}");
    p.image.rel_path = "../escape.png".into();
    assert!(matches!(cache.ensure_original(&p, "/x"), Err(TileError::Bad(_))));
}

#[test]
fn prefetch_warms_coarse_levels_in_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("library");
    let p = page(&lib, "p1", 3000, 2000, "44444444444444");
    let cache = TileCache::new(&lib, dir.path().join("layers"), 64 << 20);
    let info = cache.ensure_original(&p, "/iiif/ms/p1").unwrap();
    let want = info.coarse_tiles(ws_tiles::PREFETCH_SIDE).len() as u64;
    assert!(want > 3);
    cache.prefetch([info.clone()]);
    let t = std::time::Instant::now();
    while cache.stats().prefetched < want && t.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(cache.stats().prefetched, want);
    let before = cache.stats().misses;
    let (s, c, r) = info.coarse_tiles(ws_tiles::PREFETCH_SIDE)[0];
    cache.tile(&info, s, c, r).unwrap();
    assert_eq!(cache.stats().misses, before, "served from memory");
}

#[test]
fn neighbours_go_next_then_previous() {
    let dir = tempfile::tempdir().unwrap();
    let pages: Vec<Page> = (0..5).map(|i| { let mut p = page(dir.path(), &format!("p{i}"), 4, 4, "5"); p.order = i; p }).collect();
    let n: Vec<&str> = neighbours(&pages, 2, 2).iter().map(|p| p.page.as_str()).collect();
    assert_eq!(n, ["p3", "p1", "p4", "p0"]);
    let n: Vec<&str> = neighbours(&pages, 0, 1).iter().map(|p| p.page.as_str()).collect();
    assert_eq!(n, ["p1"]);
}

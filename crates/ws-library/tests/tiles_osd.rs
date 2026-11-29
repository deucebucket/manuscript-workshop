//! The pyramid `tiles::build_pyramid` writes must contain exactly the files
//! OpenSeadragon requests from its `info.json` (plan Review Focus 1).
mod common;

use common::osd::osd_requests;
use image::{Rgb, RgbImage};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use ws_library::tiles::{build_pyramid, TileError, TileInfo, MAX_PIXELS, MAX_SIDE};

const ID: &str = "/iiif/test-ms/f1r";

/// Smooth gradient: red encodes x, green encodes y, so a tile cut from
/// the wrong place has the wrong colour.
fn gradient(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        Rgb([
            (x as f64 * 255.0 / (w.max(2) - 1) as f64).round() as u8,
            (y as f64 * 255.0 / (h.max(2) - 1) as f64).round() as u8,
            128,
        ])
    })
}

fn jpgs_under(dir: &Path, out: &mut BTreeSet<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            jpgs_under(&p, out);
        } else if p.extension().is_some_and(|x| x == "jpg") {
            out.insert(p);
        }
    }
}

/// Build a pyramid for a synthetic `w`×`h` image and check it against
/// every OpenSeadragon request. Returns the `TileInfo` and the info.json.
fn build_and_check(w: u32, h: u32, tile: u32) -> (TileInfo, Value) {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.png");
    let source = gradient(w, h);
    source.save(&src).unwrap();
    let out = dir.path().join("tiles");

    let ti = build_pyramid(&src, &out, ID, tile).unwrap();
    (ti, check_against_osd(&out, &source))
}

/// Check the pyramid in `out`, built from `source`, against every
/// OpenSeadragon request. Returns the info.json.
fn check_against_osd(out: &Path, source: &RgbImage) -> Value {
    let (w, h) = source.dimensions();
    let info: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("info.json")).unwrap()).unwrap();
    assert_eq!(info["@id"], ID);

    let requests = osd_requests(&info);
    assert!(!requests.is_empty());
    let mut requested = BTreeSet::new();
    for t in &requests {
        let path = out.join(&t.region).join(&t.size).join("0").join("default.jpg");
        assert!(path.is_file(), "{w}x{h}: OpenSeadragon requests {t:?} but it is missing");
        let img = image::open(&path).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (t.w, t.h), "{w}x{h}: wrong pixel size for {t:?}");

        // The middle of the tile must show the matching part of its source region.
        let (rx, ry, rw, rh) = if t.region == "full" {
            (0, 0, w, h)
        } else {
            let v: Vec<u32> = t.region.split(',').map(|n| n.parse().unwrap()).collect();
            (v[0], v[1], v[2], v[3])
        };
        // The sampled tile pixel's centre, mapped back into the source
        // region, must have the gradient's colour for that position.
        let want = |start: u32, len: u32, n: u32, full: u32| {
            let pos = start as f64 + len as f64 * ((n / 2) as f64 + 0.5) / n as f64 - 0.5;
            pos * 255.0 / (full.max(2) - 1) as f64
        };
        let got = img.get_pixel(t.w / 2, t.h / 2);
        let off_x = (want(rx, rw, t.w, w) - got[0] as f64).abs();
        let off_y = (want(ry, rh, t.h, h) - got[1] as f64).abs();
        assert!(
            off_x <= 6.0 && off_y <= 6.0,
            "{w}x{h}: {t:?} shows the wrong part of the image (off by {off_x:.1}, {off_y:.1})"
        );
        requested.insert(path);
    }
    assert_eq!(requested.len(), requests.len(), "{w}x{h}: two requests share one file");

    let mut written = BTreeSet::new();
    jpgs_under(out, &mut written);
    assert_eq!(written, requested, "{w}x{h}: files present that OpenSeadragon never requests");
    info
}

#[test]
fn every_osd_url_exists() {
    build_and_check(1000, 777, 512);
    build_and_check(9078, 301, 512);
}

#[test]
fn info_json_fields() {
    let (ti, info) = build_and_check(1000, 777, 512);
    assert_eq!(ti, TileInfo { width: 1000, height: 777, scale_factors: vec![1, 2, 4] });
    assert_eq!(info["@context"], "http://iiif.io/api/image/2/context.json");
    assert_eq!(info["@id"], ID);
    assert_eq!(info["protocol"], "http://iiif.io/api/image");
    assert_eq!(info["profile"], serde_json::json!(["http://iiif.io/api/image/2/level0.json"]));
    assert_eq!(info["width"], 1000);
    assert_eq!(info["height"], 777);
    assert_eq!(
        info["tiles"],
        serde_json::json!([{ "width": 512, "scaleFactors": [1, 2, 4] }])
    );
    // `sizes` lists exactly the whole-image renditions present as `full/{w},`.
    assert_eq!(
        info["sizes"],
        serde_json::json!([{ "width": 250, "height": 195 }, { "width": 500, "height": 389 }])
    );
}

/// The `full` keywords and exact-multiple edges, at a small tile size.
#[test]
fn osd_full_keyword_and_edge_cases() {
    for (w, h) in [
        (30, 20),   // smaller than one tile: full/full
        (64, 64),   // exactly one tile
        (40, 150),  // narrower than a tile, several rows: size is `full` at scale 1
        (150, 40),  // shorter than a tile, several columns
        (128, 64),  // exact multiples, no partial edge tiles
        (129, 65),  // one-pixel edge tiles
        (333, 257), // odd both ways
        (200, 1),
    ] {
        build_and_check(w, h, 64);
    }
}

#[test]
fn rejects_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.png");
    gradient(10, 10).save(&src).unwrap();
    assert!(build_pyramid(&src, &dir.path().join("t"), ID, 0).is_err());
    assert!(build_pyramid(&dir.path().join("missing.jpg"), &dir.path().join("t"), ID, 512).is_err());
    assert!(!dir.path().join("t/info.json").exists());
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

/// A valid small PNG whose header is rewritten to claim `w`×`h`.
fn png_claiming(path: &Path, w: u32, h: u32) {
    gradient(8, 8).save(path).unwrap();
    let mut png = std::fs::read(path).unwrap();
    assert_eq!(&png[12..16], b"IHDR");
    png[16..20].copy_from_slice(&w.to_be_bytes());
    png[20..24].copy_from_slice(&h.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    std::fs::write(path, png).unwrap();
}

#[test]
fn rejects_oversize_image() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("bomb.png");
    let out = dir.path().join("t");
    // Too many pixels, too wide, too tall: each a few hundred bytes on disk.
    let just_over = (MAX_PIXELS / 10_000) as u32 + 1;
    for (w, h) in [(60_000, 60_000), (MAX_SIDE + 1, 10), (10, MAX_SIDE + 1), (just_over, 10_000)] {
        png_claiming(&src, w, h);
        match build_pyramid(&src, &out, ID, 512) {
            Err(TileError::Oversize { width, height, .. }) => assert_eq!((width, height), (w, h)),
            other => panic!("{w}x{h}: expected Oversize, got {other:?}"),
        }
        assert!(!out.join("info.json").exists());
    }
}

#[test]
fn rebuild_replaces_old_tiles_and_keeps_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.png");
    let out = dir.path().join("tiles");
    gradient(333, 257).save(&src).unwrap();
    build_pyramid(&src, &out, ID, 64).unwrap();
    std::fs::create_dir(out.join("notes")).unwrap();
    std::fs::write(out.join("notes/keep.txt"), "x").unwrap();

    // Another image and tile size: every old tile name is now an orphan.
    let source = gradient(150, 300);
    source.save(&src).unwrap();
    build_pyramid(&src, &out, ID, 128).unwrap();
    check_against_osd(&out, &source);
    assert!(out.join("notes/keep.txt").is_file());
}

#[test]
fn failed_rebuild_leaves_no_info_json() {
    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("src.png");
    let out = dir.path().join("tiles");
    gradient(100, 80).save(&src).unwrap();
    build_pyramid(&src, &out, ID, 64).unwrap();
    assert!(out.join("info.json").is_file());

    std::fs::write(&src, b"not an image").unwrap();
    assert!(build_pyramid(&src, &out, ID, 64).is_err());
    assert!(!out.join("info.json").exists());
}

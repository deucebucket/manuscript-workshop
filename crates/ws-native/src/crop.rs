//! Cropping part of a page: saving it as an item on the shelf (the same `item` records the
//! browser UI's shelf reads), and taking it as an image for the assistant. The page image is
//! decoded on a worker thread; the crop is turned like the view (quarter turns, mirror, flip)
//! and inverted when the view is.
use crate::viewer::orient::{norm_rot, Orient};
use image::RgbImage;
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use ws_core::{Author, Page};
use ws_store::Store;

pub const COLLECTION_ITEM: &str = "item";
/// Longest side of an item's thumbnail.
const THUMB_SIDE: u32 = 256;
/// Longest side of an image for the assistant.
const ASK_SIDE: u32 = 1024;

/// How the crop is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub orient: Orient,
    pub invert: bool,
    pub filter: String,
}

/// Cut `b` (fractions of the image) out of `img`, turned and inverted like the view.
pub fn cut(img: &RgbImage, b: [f64; 4], look: &Look) -> RgbImage {
    let (w, h) = (img.width() as f64, img.height() as f64);
    let x = (b[0] * w).floor().clamp(0.0, w - 1.0) as u32;
    let y = (b[1] * h).floor().clamp(0.0, h - 1.0) as u32;
    let cw = ((b[2] * w).ceil() as u32).clamp(1, img.width() - x);
    let ch = ((b[3] * h).ceil() as u32).clamp(1, img.height() - y);
    let mut out = image::imageops::crop_imm(img, x, y, cw, ch).to_image();
    // quarter turns only (a free angle is kept in the item's transform, not baked in)
    let q = (norm_rot(look.orient.rotation) / 90.0).round() as i32;
    out = match q.rem_euclid(4) {
        1 => image::imageops::rotate90(&out),
        2 => image::imageops::rotate180(&out),
        3 => image::imageops::rotate270(&out),
        _ => out,
    };
    if look.orient.mirror {
        image::imageops::flip_horizontal_in_place(&mut out);
    }
    if look.orient.flip_v {
        image::imageops::flip_vertical_in_place(&mut out);
    }
    if look.invert {
        image::imageops::invert(&mut out);
    }
    out
}

/// Scaled so the longer side is at most `side`.
pub fn fit(img: RgbImage, side: u32) -> RgbImage {
    let long = img.width().max(img.height());
    if long <= side {
        return img;
    }
    let s = side as f64 / long as f64;
    let (w, h) = (((img.width() as f64 * s).round() as u32).max(1), ((img.height() as f64 * s).round() as u32).max(1));
    image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
}

/// A PNG as a `data:` URL.
pub fn data_url(img: &RgbImage) -> Result<String, String> {
    use base64::Engine;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(img.clone()).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

/// The item record of a crop.
pub fn item_body(page: &Page, b: [f64; 4], look: &Look, thumbnail: Option<String>) -> serde_json::Value {
    let r = |v: f64| (v * 1e5).round() / 1e5;
    let mut v = json!({
        "title": format!("Item on {}", page.label),
        "page": page.page,
        "box": {"x": r(b[0]), "y": r(b[1]), "w": r(b[2]), "h": r(b[3])},
        "tags": [],
        "notes": "",
        "transform": {"rotation": look.orient.rotation, "invert": look.invert, "mirror": look.orient.mirror, "flip_v": look.orient.flip_v, "contrast": 1.0, "filter": if look.filter == crate::filters::ORIGINAL { "normal".to_string() } else { look.filter.clone() }},
    });
    if let Some(t) = thumbnail {
        v["thumbnail"] = json!(t);
    }
    v
}

/// What a crop job brings back.
pub enum Done {
    /// The item was saved (its key).
    Saved(String),
    /// An image for the assistant.
    Image(egui::ColorImage),
    Failed(String),
}

fn load(library_dir: &std::path::Path, page: &Page) -> Result<RgbImage, String> {
    let path = library_dir.join(&page.image.rel_path);
    // the bounded decode the tiles and filters use: an oversize image is refused from its header
    ws_library::tiles::decode_source(&path).map_err(|e| format!("{}: {e}", page.label))
}

/// Save a crop to the shelf, off the UI thread.
pub fn save_item(store: Store, library_dir: PathBuf, author: Author, page: Page, b: [f64; 4], look: Look) -> Receiver<Done> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let run = || -> Result<String, String> {
            let thumb = load(&library_dir, &page).map(|img| fit(cut(&img, b, &look), THUMB_SIDE)).and_then(|t| data_url(&t)).ok();
            let key = format!("item-{}", ws_core::now_ms());
            let body = item_body(&page, b, &look, thumb);
            let w = ws_store::RecordWrite { collection: COLLECTION_ITEM, manuscript: &page.manuscript, key: &key, page: Some(&page.page), body };
            store.put_record(&w, &author).map_err(|e| e.to_string())?;
            Ok(key)
        };
        let _ = tx.send(match run() {
            Ok(k) => Done::Saved(k),
            Err(e) => Done::Failed(e),
        });
    });
    rx
}

/// The crop as an image (for the clipboard and the assistant), off the UI thread.
pub fn take_image(library_dir: PathBuf, page: Page, b: [f64; 4], look: Look) -> Receiver<Done> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let r = load(&library_dir, &page).map(|img| fit(cut(&img, b, &look), ASK_SIDE));
        let _ = tx.send(match r {
            Ok(img) => {
                let rgba: Vec<u8> = img.pixels().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
                Done::Image(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &rgba))
            }
            Err(e) => Done::Failed(e),
        });
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(rotation: f64, mirror: bool, invert: bool) -> Look {
        Look { orient: Orient { rotation, mirror, flip_v: false }, invert, filter: "original".into() }
    }

    #[test]
    fn crops_turn_and_invert_like_the_view() {
        let img = RgbImage::from_fn(100, 50, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let c = cut(&img, [0.1, 0.2, 0.5, 0.4], &look(0.0, false, false));
        assert_eq!(c.dimensions(), (50, 20));
        assert_eq!(c.get_pixel(0, 0).0, [10, 10, 0]);
        let r = cut(&img, [0.1, 0.2, 0.5, 0.4], &look(90.0, false, false));
        assert_eq!(r.dimensions(), (20, 50), "a quarter turn swaps the sides");
        let m = cut(&img, [0.0, 0.0, 1.0, 1.0], &look(0.0, true, true));
        assert_eq!(m.get_pixel(0, 0).0, [255 - 99, 255, 255], "mirrored and inverted");
        let tiny = cut(&img, [0.999, 0.999, 0.0001, 0.0001], &look(0.0, false, false));
        assert_eq!(tiny.dimensions(), (1, 1), "never empty");
        assert_eq!(fit(RgbImage::new(1000, 500), 256).dimensions(), (256, 128));
        assert!(data_url(&RgbImage::new(4, 4)).unwrap().starts_with("data:image/png;base64,"));
    }

    #[test]
    fn saves_an_item_the_shelf_reads() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("library/ms")).unwrap();
        RgbImage::from_fn(64, 40, |x, _| image::Rgb([x as u8 * 3, 9, 9])).save(root.join("library/ms/p.png")).unwrap();
        let store = Store::open(&root.join("w.db")).unwrap();
        let page = Page { manuscript: "m".into(), page: "p".into(), label: "P".into(), order: 1, image: ws_core::ImageVersion { sha256: "ab".into(), width: 64, height: 40, rel_path: "ms/p.png".into() } };
        let rx = save_item(store.clone(), root.join("library"), "reader".parse().unwrap(), page, [0.25, 0.25, 0.5, 0.5], look(180.0, false, false));
        let key = match rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap() {
            Done::Saved(k) => k,
            Done::Failed(e) => panic!("{e}"),
            Done::Image(_) => unreachable!(),
        };
        let rec = store.get_record(COLLECTION_ITEM, "m", &key).unwrap().unwrap();
        assert_eq!(rec.body["box"]["w"], 0.5);
        assert_eq!(rec.body["transform"]["rotation"], 180.0);
        assert_eq!(rec.body["transform"]["filter"], "normal");
        assert!(rec.body["thumbnail"].as_str().unwrap().starts_with("data:image/png"));
        assert_eq!(rec.page.as_deref(), Some("p"));
    }
}

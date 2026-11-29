#![allow(dead_code)]
use ws_core::{ImageVersion, Page};

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).unwrap()
}

/// Manuscript page with a 1000x2000 image.
pub fn page(id: &str, label: &str, order: u32, file: &str) -> Page {
    Page {
        manuscript: "ms".into(),
        page: id.into(),
        label: label.into(),
        order,
        image: ImageVersion { sha256: "00".into(), width: 1000, height: 2000, rel_path: file.into() },
    }
}

pub fn two_pages(label_a: &str, label_b: &str, file_a: &str, file_b: &str) -> Vec<Page> {
    vec![page("p1", label_a, 0, file_a), page("p2", label_b, 1, file_b)]
}

/// Compare a box with `want` to 1e-9.
pub fn same(b: ws_core::LineBox, want: [f64; 4]) {
    let got = [b.x, b.y, b.w, b.h];
    assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9), "{got:?} != {want:?}");
}

//! A crafted PDF must be refused, not inflated.
mod common;
use common::*;
use lopdf::{dictionary, Document, Object, Stream};
use std::path::Path;
use ws_import::{preview, PdfLimits, PreviewCtx};

/// A one-page PDF whose one image is a Flate stream that inflates to `inflated` bytes of zeros
/// while claiming to be 100x100 pixels.
fn pdf_with_bomb(path: &Path, inflated: usize) {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut bomb = Stream::new(
        dictionary! {"Type" => "XObject", "Subtype" => "Image", "Width" => 100, "Height" => 100, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8},
        vec![0u8; inflated],
    );
    bomb.compress().unwrap();
    assert!(bomb.content.len() < inflated / 100, "it must be small on disk: {} bytes", bomb.content.len());
    let img = doc.add_object(bomb);
    let content = doc.add_object(Stream::new(dictionary! {}, b"q 100 0 0 100 0 0 cm /Im0 Do Q".to_vec()));
    let page = doc.add_object(dictionary! {"Type" => "Page", "Parent" => pages_id, "Contents" => content,
        "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()], "Resources" => dictionary! {"XObject" => dictionary! {"Im0" => img}}});
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! {"Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1}));
    let catalog = doc.add_object(dictionary! {"Type" => "Catalog", "Pages" => pages_id});
    doc.trailer.set("Root", catalog);
    doc.save(path).unwrap();
}

fn ctx(limits: PdfLimits) -> PreviewCtx {
    PreviewCtx { pdf_limits: limits, ..preview_ctx() }
}

const SMALL: PdfLimits = PdfLimits { max_file_bytes: 1 << 20, max_decoded_bytes: 1 << 20 };

#[test]
fn an_image_stream_that_inflates_past_the_limit_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bomb.pdf");
    pdf_with_bomb(&path, 8 << 20);
    assert!(std::fs::metadata(&path).unwrap().len() < 1 << 20);
    let plan = preview(&path.to_string_lossy(), &ctx(SMALL)).unwrap();
    assert!(plan.pages.is_empty(), "{:?}", plan.pages);
    assert!(plan.warnings.iter().any(|w| w.starts_with("page 1:") && w.contains("cannot decode the image")), "{:?}", plan.warnings);
}

#[test]
fn a_pdf_over_the_file_limit_is_refused_before_it_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.pdf");
    pdf_with_bomb(&path, 1 << 20);
    let tiny = PdfLimits { max_file_bytes: 100, ..SMALL };
    let err = preview(&path.to_string_lossy(), &ctx(tiny)).unwrap_err().to_string();
    assert!(err.contains("the limit is 100") && err.contains("pdf_max_mb"), "{err}");
}

#[test]
fn the_default_limits_are_bounded_well_below_the_old_four_gib() {
    let d = PdfLimits::default();
    assert_eq!((d.max_file_bytes, d.max_decoded_bytes), (512 << 20, 256 << 20));
}

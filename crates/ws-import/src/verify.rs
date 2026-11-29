//! Is this really a whole image? Checked on every original the importer reads from disk, so a
//! damaged file is reported as a failed page instead of being stored (and tiled as a grey page).
use ws_library::provenance::truncation;

/// What the first bytes of a file look like, in words.
fn looks_like(bytes: &[u8]) -> &'static str {
    let head = &bytes[..bytes.len().min(512)];
    if head.starts_with(b"%PDF") {
        "a PDF"
    } else if head.starts_with(b"PK\x03\x04") {
        "a zip archive"
    } else if head.starts_with(b"GIF8") {
        "a GIF"
    } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
        "a WebP image (not supported: use jpg, png or tif)"
    } else if head.trim_ascii_start().starts_with(b"<") {
        "markup (HTML or XML), not an image"
    } else if head.iter().all(|b| b.is_ascii_graphic() || b.is_ascii_whitespace()) {
        "plain text, not an image"
    } else {
        "unknown data"
    }
}

fn is_jpeg(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
}

fn is_png(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
}

fn is_tiff(b: &[u8]) -> bool {
    b.starts_with(b"II*\0") || b.starts_with(b"MM\0*")
}

/// `Ok` when `bytes` is a complete jpg, png or tif that decodes. `name` is only used in messages.
pub(crate) fn verify_image(bytes: &[u8], name: &str) -> Result<(), String> {
    if bytes.is_empty() {
        return Err(format!("{name}: the file is empty"));
    }
    if !(is_jpeg(bytes) || is_png(bytes) || is_tiff(bytes)) {
        return Err(format!("{name}: not a jpg, png or tif image: the content is {}, whatever the file name says", looks_like(bytes)));
    }
    let head = &bytes[..bytes.len().min(16)];
    if let Some(why) = truncation(head, &bytes[bytes.len().saturating_sub(64)..]) {
        return Err(format!("{name}: {why}"));
    }
    if is_tiff(bytes) {
        return Ok(()); // converted to PNG by the loader, which decodes it
    }
    image::load_from_memory(bytes).map(drop).map_err(|e| format!("{name}: damaged image, it does not decode ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([(x * 4) as u8, (y * 5) as u8, 90]));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_whole_jpeg_passes_and_a_cut_one_is_named() {
        let whole = jpeg();
        assert!(verify_image(&whole, "a.jpg").is_ok());
        let cut = &whole[..whole.len() / 2];
        let why = verify_image(cut, "a.jpg").unwrap_err();
        assert!(why.contains("cut short"), "{why}");
    }

    #[test]
    fn other_content_is_described_not_called_corrupt() {
        assert!(verify_image(b"", "a.jpg").unwrap_err().contains("empty"));
        assert!(verify_image(b"hello there\n", "a.jpg").unwrap_err().contains("plain text"));
        assert!(verify_image(b"%PDF-1.4 ...", "a.png").unwrap_err().contains("a PDF"));
        assert!(verify_image(b"PK\x03\x04zzzz", "a.png").unwrap_err().contains("zip"));
    }

    #[test]
    fn damaged_middle_with_a_good_ending_is_caught_by_the_decoder_or_passes_whole() {
        let mut bad = jpeg();
        let mid = bad.len() / 2;
        for b in &mut bad[mid..mid + 40] {
            *b = 0xFF;
        }
        // Whatever the decoder makes of it, the call must not panic.
        let _ = verify_image(&bad, "a.jpg");
    }
}

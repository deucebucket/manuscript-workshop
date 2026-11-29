//! PDF pages that are one embedded image: the image is lifted out as it is
//! (JPEG streams) or re-encoded losslessly (Flate-coded RGB or gray).
use lopdf::{Document, LoadOptions, Object, ObjectId};
use std::io::Cursor;
use std::path::Path;

/// Most indirect objects a PDF may hold.
const MAX_OBJECTS: usize = 2_000_000;
/// Most pages a PDF may have.
pub const MAX_PAGES: usize = 20_000;
/// Largest embedded image stream taken as it is.
const MAX_STREAM: usize = 512 << 20;

/// What a PDF may cost in memory. The whole file is read into memory, and a stream can inflate to
/// far more than its stored size, so both are bounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfLimits {
    /// Largest PDF file read, in bytes.
    pub max_file_bytes: u64,
    /// Most one stream may inflate to, in bytes: object and cross-reference streams while the
    /// file is loaded, and an image's data when it is decoded.
    pub max_decoded_bytes: usize,
}

impl Default for PdfLimits {
    fn default() -> Self {
        PdfLimits { max_file_bytes: 512 << 20, max_decoded_bytes: 256 << 20 }
    }
}
/// Most pixels one image may have (the tile builder's own limit).
const MAX_PIXELS: u64 = 150_000_000;

pub struct Extracted {
    pub bytes: Vec<u8>,
    pub ext: &'static str,
}

pub fn open(path: &Path, limits: &PdfLimits) -> Result<Document, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > limits.max_file_bytes {
        return Err(format!("the PDF is {len} bytes; the limit is {} (set [import] pdf_max_mb)", limits.max_file_bytes));
    }
    let options = LoadOptions { max_decompressed_size: Some(limits.max_decoded_bytes), ..LoadOptions::default() };
    let doc = Document::load_with_options(path, options).map_err(|e| format!("cannot read the PDF: {e}"))?;
    if doc.is_encrypted() {
        return Err("the PDF is encrypted".into());
    }
    if doc.objects.len() > MAX_OBJECTS {
        return Err(format!("the PDF has {} objects; the limit is {MAX_OBJECTS}", doc.objects.len()));
    }
    let pages = doc.get_pages().len();
    if pages > MAX_PAGES {
        return Err(format!("the PDF has {pages} pages; the limit is {MAX_PAGES}"));
    }
    Ok(doc)
}

fn png_bytes(width: u32, height: u32, color: image::ExtendedColorType, data: &[u8]) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let mut out = Cursor::new(Vec::new());
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(data, width, height, color)
        .map_err(|e| format!("cannot re-encode the image: {e}"))?;
    Ok(out.into_inner())
}

/// The single image of a page, or why it cannot be taken.
pub fn extract_page(doc: &Document, page: ObjectId, limits: &PdfLimits) -> Result<Extracted, String> {
    let images = doc.get_page_images(page).map_err(|e| format!("cannot list the page's images: {e}"))?;
    let img = match images.as_slice() {
        [one] => one,
        [] => return Err("the page has no embedded image (it needs a renderer)".into()),
        many => return Err(format!("the page has {} images (it needs a renderer)", many.len())),
    };
    if img.content.len() > MAX_STREAM {
        return Err(format!("the embedded image is {} bytes; the limit is {MAX_STREAM}", img.content.len()));
    }
    if img.width <= 0 || img.height <= 0 || (img.width as u64).saturating_mul(img.height as u64) > MAX_PIXELS {
        return Err(format!("the embedded image is {}x{} pixels; the limit is {MAX_PIXELS} pixels", img.width, img.height));
    }
    let filters = img.filters.clone().unwrap_or_default();
    if filters.last().map(String::as_str) == Some("DCTDecode") && filters.len() == 1 {
        return Ok(Extracted { bytes: img.content.to_vec(), ext: "jpg" });
    }
    let unsupported = |why: &str| Err(format!("image encoding not supported ({why})"));
    if filters.iter().any(|f| !matches!(f.as_str(), "FlateDecode" | "Fl")) {
        return unsupported(&filters.join("+"));
    }
    let stream = match doc.get_object(img.id) {
        Ok(Object::Stream(s)) => s,
        _ => return Err("the image stream is missing".into()),
    };
    let (w, h) = (img.width as u32, img.height as u32);
    let bpc = img.bits_per_component.unwrap_or(8);
    let color = match (img.color_space.as_deref(), bpc) {
        (Some("DeviceRGB" | "CalRGB"), 8) => image::ExtendedColorType::Rgb8,
        (Some("DeviceGray" | "CalGray"), 8) => image::ExtendedColorType::L8,
        (cs, bits) => return unsupported(&format!("{} at {bits} bits", cs.unwrap_or("no color space"))),
    };
    let channels = if color == image::ExtendedColorType::Rgb8 { 3 } else { 1 };
    let need = (w as usize).saturating_mul(h as usize).saturating_mul(channels);
    if need > limits.max_decoded_bytes {
        return Err(format!("the image would decode to {need} bytes; the limit is {}", limits.max_decoded_bytes));
    }
    let data = stream
        .decompressed_content_with_limit(limits.max_decoded_bytes)
        .map_err(|e| format!("cannot decode the image: {e}"))?;
    if data.len() < w as usize * h as usize * channels {
        return Err("the image data is shorter than its size says".into());
    }
    Ok(Extracted { bytes: png_bytes(w, h, color, &data[..w as usize * h as usize * channels])?, ext: "png" })
}

/// Page object ids in page order.
pub fn page_ids(doc: &Document) -> Vec<ObjectId> {
    doc.get_pages().into_values().collect()
}

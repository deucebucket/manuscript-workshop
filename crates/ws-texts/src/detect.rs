//! Format detection by content. The file extension only breaks ties (CSV or TSV against plain text).
use crate::{ivtff, table, Format};

const HEAD: usize = 64 * 1024;

/// Guess the format of `bytes`. A misleading extension never overrides what the content shows.
pub fn detect(bytes: &[u8], file_name: Option<&str>) -> Format {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(HEAD)]).into_owned();
    let lower = head.to_ascii_lowercase();
    let t = lower.trim_start();
    if t.starts_with('<') {
        if lower.contains("<pcgts") || (lower.contains("<page ") && lower.contains("imagewidth")) {
            return Format::PageXml;
        }
        if lower.contains("<alto") {
            return Format::Alto;
        }
        if lower.contains("ocr_page") || lower.contains("ocr_line") || lower.contains("ocrx_word") || lower.contains("ocr-system") {
            return Format::Hocr;
        }
        if lower.contains("<tei") || lower.contains("<teiheader") || lower.contains("tei-c.org") {
            return Format::Tei;
        }
    }
    if ivtff::looks_like(&head) {
        return Format::Ivtff;
    }
    let ext = file_name.and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase());
    if let Some(f) = table::sniff(&head, ext.as_deref()) {
        return f;
    }
    Format::PlainText
}

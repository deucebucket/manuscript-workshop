//! Text and transcription import: detect a file's format by content, parse it into pages of
//! lines (with line boxes where the format has coordinates), align those pages to a manuscript's
//! pages, and write them as text layers. Manuscript-agnostic; no network, no external tools.
//!
//! Flow: [`detect`] -> [`parse`] -> [`align`] -> [`to_layers`] -> [`import`], or [`preview`] for
//! the first three as a serializable summary.
mod align;
mod align_opts;
mod alto;
mod detect;
mod hocr;
mod import;
mod nottext;
mod ivtff;
mod layers;
mod pagexml;
mod plain;
mod preview;
mod table;
mod tei;
mod xml;

pub use align::{align, align_with, AlignMethod, Alignment};
pub use align_opts::{parse_map, AlignMode, AlignOptions, AlignSuggestion};
pub use detect::detect;
pub use import::{import, ImportCounts};
pub use layers::to_layers;
pub use preview::{preview, preview_as, preview_as_with, preview_with, Preview, PreviewPage};

use serde::Serialize;
use std::str::FromStr;

/// Largest input accepted, in bytes.
pub const MAX_INPUT_BYTES: usize = 32 * 1024 * 1024;
/// Most lines accepted from one input.
pub const MAX_PARSED_LINES: usize = 400_000;

#[derive(Debug, thiserror::Error)]
pub enum TextError {
    #[error("input is larger than {max} bytes")]
    TooLarge { max: usize },
    #[error("document type declarations (DTDs) and entity definitions are not accepted")]
    Dtd,
    #[error("{0}")]
    NotText(String),
    #[error("invalid {format}: {msg}")]
    Parse { format: &'static str, msg: String },
    #[error("invalid text layer: {0}")]
    Invalid(String),
    #[error("store: {0}")]
    Store(#[from] ws_store::StoreError),
}

pub type Result<T> = std::result::Result<T, TextError>;

/// A supported text or transcription format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Format {
    PlainText,
    Tei,
    PageXml,
    Alto,
    /// IVTFF-style transliteration with `<page.line>` locators.
    Ivtff,
    Csv,
    Tsv,
    Hocr,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::PlainText => "plain",
            Format::Tei => "tei",
            Format::PageXml => "page-xml",
            Format::Alto => "alto",
            Format::Ivtff => "ivtff",
            Format::Csv => "csv",
            Format::Tsv => "tsv",
            Format::Hocr => "hocr",
        }
    }
}

impl FromStr for Format {
    type Err = String;
    fn from_str(s: &str) -> std::result::Result<Format, String> {
        Ok(match s.trim().to_ascii_lowercase().replace(['_', ' '], "-").as_str() {
            "plain" | "plain-text" | "plaintext" | "text" | "txt" => Format::PlainText,
            "tei" | "tei-xml" => Format::Tei,
            "page-xml" | "pagexml" | "page" => Format::PageXml,
            "alto" | "alto-xml" => Format::Alto,
            "ivtff" => Format::Ivtff,
            "csv" => Format::Csv,
            "tsv" => Format::Tsv,
            "hocr" => Format::Hocr,
            other => return Err(format!("unknown format {other:?} (plain, tei, page-xml, alto, ivtff, csv, tsv, hocr)")),
        })
    }
}

/// One transcribed line.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedLine {
    /// The format's own line label, or a running number from 1.
    pub n: String,
    pub text: String,
    /// `[x0, y0, x1, y1]` in the page's coordinate frame (see [`ParsedPage::size`]).
    pub bbox: Option<[f64; 4]>,
}

/// One page of a parsed text.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedPage {
    /// The format's own page id or label, when it has one.
    pub id: Option<String>,
    /// Position in the file, from 0.
    pub order: usize,
    /// The coordinate frame (width, height) of `bbox` values, when the format states it.
    pub size: Option<(u32, u32)>,
    /// Name of the page image the format points at, when it does.
    pub image: Option<String>,
    /// The boxes are already fractions of the page (0..1).
    pub normalized: bool,
    pub lines: Vec<ParsedLine>,
}

impl ParsedPage {
    pub(crate) fn new(id: Option<String>) -> ParsedPage {
        ParsedPage { id, order: 0, size: None, image: None, normalized: false, lines: Vec::new() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParsedText {
    pub format: Format,
    pub pages: Vec<ParsedPage>,
    pub warnings: Vec<String>,
}

/// Parse `bytes` as `format`. Input over [`MAX_INPUT_BYTES`] is refused; XML with a DTD is refused.
pub fn parse(bytes: &[u8], format: Format) -> Result<ParsedText> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(TextError::TooLarge { max: MAX_INPUT_BYTES });
    }
    nottext::check(bytes)?;
    let mut warnings = Vec::new();
    let mut pages = match format {
        Format::PlainText => plain::parse(bytes, &mut warnings),
        Format::Tei => tei::parse(bytes, &mut warnings)?,
        Format::PageXml => pagexml::parse(bytes, &mut warnings)?,
        Format::Alto => alto::parse(bytes, &mut warnings)?,
        Format::Ivtff => ivtff::parse(bytes, &mut warnings),
        Format::Csv => table::parse(bytes, b',', &mut warnings)?,
        Format::Tsv => table::parse(bytes, b'\t', &mut warnings)?,
        Format::Hocr => hocr::parse(bytes, &mut warnings)?,
    };
    pages.retain(|p| !p.lines.is_empty());
    let total: usize = pages.iter().map(|p| p.lines.len()).sum();
    if total > MAX_PARSED_LINES {
        return Err(TextError::Parse { format: format.name(), msg: format!("more than {MAX_PARSED_LINES} lines") });
    }
    for (i, p) in pages.iter_mut().enumerate() {
        p.order = i;
        if p.lines.len() > 2_000 {
            warnings.push(format!("page {} has {} lines; only the first 2000 can be stored", page_name(p), p.lines.len()));
        }
    }
    if pages.is_empty() {
        warnings.push("no text lines found".into());
    }
    Ok(ParsedText { format, pages, warnings })
}

pub(crate) fn page_name(p: &ParsedPage) -> String {
    p.id.clone().or_else(|| p.image.clone()).unwrap_or_else(|| format!("#{}", p.order + 1))
}

/// Collapse runs of whitespace to single spaces and trim.
pub(crate) fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// UTF-8 text without a BOM (invalid bytes become U+FFFD).
pub(crate) fn decode(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(b).into_owned()
}

/// A running line label.
pub(crate) fn auto_n(lines: &[ParsedLine]) -> String {
    (lines.len() + 1).to_string()
}

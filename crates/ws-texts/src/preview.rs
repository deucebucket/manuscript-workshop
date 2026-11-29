//! A serializable summary of what an import would do, for the UIs.
use crate::align_opts::suggest;
use crate::{align_with, detect, parse, AlignOptions, AlignSuggestion, Alignment, Format, ParsedText, Result};
use serde::Serialize;
use ws_core::Page;

const SAMPLE_LINES: usize = 5;

#[derive(Debug, Clone, Serialize)]
pub struct PreviewPage {
    pub index: usize,
    pub id: Option<String>,
    pub lines: usize,
    /// Lines that carry a box.
    pub boxes: usize,
    /// The manuscript page it would be written to.
    pub matched_to: Option<String>,
    /// First lines, as `n: text`.
    pub sample: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub format: Format,
    pub pages: usize,
    pub lines: usize,
    pub sample: Vec<PreviewPage>,
    pub alignment: Alignment,
    /// Set when the automatic alignment leaves text pages over: pass `align: order` and `start`
    /// to line them up that way.
    pub suggestion: Option<AlignSuggestion>,
    pub warnings: Vec<String>,
}

pub fn preview(bytes: &[u8], file_name: Option<&str>, pages: &[Page]) -> Result<Preview> {
    preview_with(bytes, file_name, pages, &AlignOptions::default())
}

/// [`preview`] aligned as the caller asks.
pub fn preview_with(bytes: &[u8], file_name: Option<&str>, pages: &[Page], opts: &AlignOptions) -> Result<Preview> {
    preview_as_with(bytes, detect(bytes, file_name), pages, opts)
}

/// [`preview`] with the format chosen by the caller.
pub fn preview_as(bytes: &[u8], format: Format, pages: &[Page]) -> Result<Preview> {
    preview_as_with(bytes, format, pages, &AlignOptions::default())
}

/// [`preview_as`] aligned as the caller asks.
pub fn preview_as_with(bytes: &[u8], format: Format, pages: &[Page], opts: &AlignOptions) -> Result<Preview> {
    let parsed = parse(bytes, format)?;
    Ok(summarize(&parsed, pages, opts))
}

pub(crate) fn summarize(parsed: &ParsedText, pages: &[Page], opts: &AlignOptions) -> Preview {
    let alignment = align_with(parsed, pages, opts);
    let suggestion = if opts.is_default() { suggest(parsed, pages, alignment.matches.len()) } else { None };
    let mut warnings = parsed.warnings.clone();
    warnings.extend(alignment.warnings.iter().cloned());
    if alignment.matches.is_empty() {
        warnings.push("no page of the text matches a page of the manuscript".into());
    } else {
        if !alignment.unmatched_parsed.is_empty() {
            warnings.push(format!("{} page(s) of the text match no manuscript page", alignment.unmatched_parsed.len()));
        }
    }
    let sample = parsed
        .pages
        .iter()
        .enumerate()
        .map(|(index, p)| PreviewPage {
            index,
            id: p.id.clone(),
            lines: p.lines.len(),
            boxes: p.lines.iter().filter(|l| l.bbox.is_some()).count(),
            matched_to: alignment.matches.iter().find(|(i, _)| *i == index).map(|(_, id)| id.clone()),
            sample: p.lines.iter().take(SAMPLE_LINES).map(|l| format!("{}: {}", l.n, l.text)).collect(),
        })
        .collect();
    Preview { format: parsed.format, pages: parsed.pages.len(), lines: parsed.pages.iter().map(|p| p.lines.len()).sum(), sample, alignment, suggestion, warnings }
}

//! Align parsed pages to a manuscript's pages: by label, else by image file name, else by order
//! when the counts are equal. The method that matched is reported. [`align_with`] adds the
//! alignments a caller can ask for (by order from a start page, an explicit map).
use crate::align_opts::{by_map, by_order, sorted, AlignMode, AlignOptions};
use crate::ParsedText;
use serde::Serialize;
use ws_core::Page;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlignMethod {
    Label,
    ImageName,
    Order,
    /// Nothing could be matched.
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alignment {
    /// `(index into parsed.pages, manuscript page id)`, in parsed order.
    pub matches: Vec<(usize, String)>,
    pub unmatched_parsed: Vec<usize>,
    /// Manuscript page ids no parsed page matched.
    pub unmatched_pages: Vec<String>,
    pub method: AlignMethod,
    /// The alignment in words, e.g. `by order, starting at f12r`.
    pub how: String,
    /// Problems with the options (an unknown start page, a map entry that names nothing).
    pub warnings: Vec<String>,
}

const PREFIXES: [&str; 12] = ["folio", "fol.", "fol", "page", "pag.", "pg.", "pp.", "leaf", "p.", "f.", "p", "f"];

/// Lower-case, drop common prefixes (`f`, `fol.`, `p.`, ...) before a number, spaces, dots and
/// leading zeros: `Fol. 001r` and `1r` give the same key.
pub(crate) fn norm_label(s: &str) -> String {
    let mut t = s.trim().to_lowercase();
    for p in PREFIXES {
        if let Some(rest) = t.strip_prefix(p) {
            if rest.trim_start_matches([' ', '.']).starts_with(|c: char| c.is_ascii_digit()) {
                t = rest.to_string();
                break;
            }
        }
    }
    let t: String = t.chars().filter(|c| !matches!(c, ' ' | '.' | '_')).collect();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let zeros = t.chars().take(digits.saturating_sub(1)).take_while(|c| *c == '0').count();
    t[zeros..].to_string()
}

/// File name without directory and extension, lower-case.
pub(crate) fn stem(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    base.rsplit_once('.').map(|(s, _)| s).unwrap_or(base).to_lowercase()
}

/// Pair each parsed page (by its key) with the first unused manuscript page holding that key.
fn pair(parsed: &[Option<String>], pages: &[(&Page, Vec<String>)]) -> Vec<(usize, usize)> {
    let mut used = vec![false; pages.len()];
    let mut out = Vec::new();
    for (i, key) in parsed.iter().enumerate() {
        let Some(key) = key.as_ref().filter(|k| !k.is_empty()) else { continue };
        if let Some(j) = (0..pages.len()).find(|&j| !used[j] && pages[j].1.contains(key)) {
            used[j] = true;
            out.push((i, j));
        }
    }
    out
}

pub fn align(parsed: &ParsedText, pages: &[Page]) -> Alignment {
    align_with(parsed, pages, &AlignOptions::default())
}

/// [`align`] as the caller asks: automatically (the default), by order from a start page, or
/// through an explicit map. An explicit request is never second-guessed: pages the request does
/// not cover are reported as unmatched.
pub fn align_with(parsed: &ParsedText, pages: &[Page], opts: &AlignOptions) -> Alignment {
    let sorted = sorted(pages);
    let (method, (pairs, mut warnings), how) = match opts.mode() {
        AlignMode::Auto => return auto(parsed, pages, &sorted),
        AlignMode::Order => {
            let found = by_order(parsed, &sorted, opts);
            let how = found.0.first().map_or("by order".to_string(), |&(_, j)| format!("by order, starting at {}", sorted[j].label));
            (AlignMethod::Order, found, how)
        }
        AlignMode::Map => {
            let found = by_map(parsed, &sorted, opts);
            let how = format!("by the given map ({} pair(s))", found.0.len());
            (AlignMethod::Label, found, how)
        }
    };
    if pairs.is_empty() {
        warnings.push("the alignment matches no page".into());
    }
    finish(parsed, &sorted, pairs, method, how, warnings)
}

fn finish(parsed: &ParsedText, sorted: &[&Page], pairs: Vec<(usize, usize)>, method: AlignMethod, how: String, warnings: Vec<String>) -> Alignment {
    let matches: Vec<(usize, String)> = pairs.iter().map(|&(i, j)| (i, sorted[j].page.clone())).collect();
    let unmatched_parsed = (0..parsed.pages.len()).filter(|i| !matches.iter().any(|(m, _)| m == i)).collect();
    let unmatched_pages = sorted.iter().map(|p| p.page.clone()).filter(|id| !matches.iter().any(|(_, m)| m == id)).collect();
    let method = if matches.is_empty() { AlignMethod::None } else { method };
    Alignment { matches, unmatched_parsed, unmatched_pages, method, how, warnings }
}

fn auto(parsed: &ParsedText, pages: &[Page], sorted: &[&Page]) -> Alignment {
    let by_label: Vec<(&Page, Vec<String>)> = sorted.iter().map(|p| (*p, vec![norm_label(&p.label), norm_label(&p.page)])).collect();
    let by_image: Vec<(&Page, Vec<String>)> = sorted.iter().map(|p| (*p, vec![stem(&p.image.rel_path), stem(&p.label)])).collect();

    let ids: Vec<Option<String>> = parsed.pages.iter().map(|p| p.id.as_deref().map(norm_label)).collect();
    let imgs: Vec<Option<String>> = parsed.pages.iter().map(|p| p.image.as_deref().map(stem)).collect();

    let (mut method, mut pairs) = (AlignMethod::Label, pair(&ids, &by_label));
    if pairs.is_empty() {
        (method, pairs) = (AlignMethod::ImageName, pair(&imgs, &by_image));
    }
    if pairs.is_empty() && !pages.is_empty() && parsed.pages.len() == pages.len() {
        (method, pairs) = (AlignMethod::Order, (0..pages.len()).map(|i| (i, i)).collect());
    }
    if pairs.is_empty() {
        method = AlignMethod::None;
    }
    let how = match method {
        AlignMethod::Label => "by page label",
        AlignMethod::ImageName => "by image file name",
        AlignMethod::Order => "by order (the counts are equal)",
        AlignMethod::None => "nothing matches",
    };
    finish(parsed, sorted, pairs, method, how.to_string(), Vec::new())
}

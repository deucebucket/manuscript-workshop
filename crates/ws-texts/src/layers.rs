//! Turn aligned parsed pages into text layers with boxes normalized to the page image.
use crate::{Alignment, ParsedPage, ParsedText};
use ws_core::{LineBox, TextLayer, TextLine};
use ws_core::Page;

fn cut(s: &str, max: usize) -> String {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// The frame boxes are measured in: the format's own, else fractions, else the page image.
fn frame(p: &ParsedPage, page: &Page) -> Option<(f64, f64)> {
    if p.normalized {
        return Some((1.0, 1.0));
    }
    let (w, h) = p.size.unwrap_or((page.image.width, page.image.height));
    (w > 0 && h > 0).then_some((w as f64, h as f64))
}

fn norm_box(b: &[f64; 4], (fw, fh): (f64, f64)) -> Option<LineBox> {
    let c = |v: f64, max: f64| (v / max).clamp(0.0, 1.0);
    let (x0, y0, x1, y1) = (c(b[0], fw), c(b[1], fh), c(b[2], fw), c(b[3], fh));
    (x1 > x0 && y1 > y0).then_some(LineBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

fn layer(p: &ParsedPage, page: &Page, label: &str, boxes: bool) -> TextLayer {
    let fr = frame(p, page).filter(|_| boxes);
    let lines = p
        .lines
        .iter()
        .take(2_000)
        .map(|l| TextLine {
            n: cut(&l.n, 64),
            text: cut(&l.text, 4_000),
            r#box: fr.and_then(|f| l.bbox.as_ref().and_then(|b| norm_box(b, f))),
            glyphs: None,
            conf: None,
            flags: Vec::new(),
        })
        .collect();
    let label = if label.trim().is_empty() { "imported" } else { label };
    TextLayer { label: cut(label, 120), font: false, note: None, lines }
}

/// One `(page id, layer)` per matched page that has lines, in parsed order. Boxes are clamped to
/// the page; every layer passes [`TextLayer::validate`] (a layer that cannot be made valid is left out).
pub fn to_layers(parsed: &ParsedText, alignment: &Alignment, pages: &[Page], label: &str) -> Vec<(String, TextLayer)> {
    let mut out = Vec::new();
    for (pi, page_id) in &alignment.matches {
        let (Some(p), Some(page)) = (parsed.pages.get(*pi), pages.iter().find(|m| &m.page == page_id)) else { continue };
        if p.lines.is_empty() {
            continue;
        }
        let l = [true, false].into_iter().map(|boxes| layer(p, page, label, boxes)).find(|l| l.validate().is_ok());
        if let Some(l) = l {
            out.push((page_id.clone(), l));
        }
    }
    out
}

//! hOCR: `ocr_page` (title `bbox x0 y0 x1 y1` is the frame, `image "name"` the page image) and
//! `ocr_line` (also `ocr_textfloat`, `ocr_header`, `ocr_caption`) with a `title="bbox ..."` box.
//! The words (`ocrx_word`) of a line are joined by spaces; a line without word elements keeps its
//! whitespace-normalized text.
use crate::xml::{attr, tokens, Tok};
use crate::{squash, ParsedLine, ParsedPage, Result};

const LINES: [&str; 4] = ["ocr_line", "ocr_textfloat", "ocr_header", "ocr_caption"];

fn has_class(attrs: &[(String, String)], names: &[&str]) -> bool {
    attr(attrs, "class").is_some_and(|c| c.split_whitespace().any(|w| names.contains(&w)))
}

fn title_bbox(attrs: &[(String, String)]) -> Option<[f64; 4]> {
    let t = attr(attrs, "title")?;
    let part = t.split(';').map(str::trim).find_map(|p| p.strip_prefix("bbox "))?;
    let v: Vec<f64> = part.split_whitespace().map(|n| n.parse::<f64>().ok()).collect::<Option<_>>()?;
    (v.len() == 4 && v[2] > v[0] && v[3] > v[1]).then(|| [v[0], v[1], v[2], v[3]])
}

fn title_image(attrs: &[(String, String)]) -> Option<String> {
    let t = attr(attrs, "title")?;
    let part = t.split(';').map(str::trim).find_map(|p| p.strip_prefix("image "))?;
    let name = part.trim().trim_matches(['"', '\'']);
    Some(name.rsplit(['/', '\\']).next().unwrap_or(name).to_string()).filter(|s| !s.is_empty())
}

#[derive(Default)]
struct Line {
    depth: usize,
    bbox: Option<[f64; 4]>,
    words: Vec<String>,
    word: Option<(usize, String)>,
    raw: String,
}

fn finish(line: &mut Option<Line>, pages: &mut Vec<ParsedPage>) {
    let Some(l) = line.take() else { return };
    let text = if l.words.is_empty() { squash(&l.raw) } else { l.words.join(" ") };
    if text.is_empty() {
        return;
    }
    if pages.is_empty() {
        pages.push(ParsedPage::new(None));
    }
    let p = pages.last_mut().expect("non-empty");
    let n = crate::auto_n(&p.lines);
    p.lines.push(ParsedLine { n, text, bbox: l.bbox });
}

pub fn parse(bytes: &[u8], warnings: &mut Vec<String>) -> Result<Vec<ParsedPage>> {
    let mut pages: Vec<ParsedPage> = Vec::new();
    let mut line: Option<Line> = None;
    let mut depth = 0usize;
    for t in tokens(bytes, true, "hOCR")? {
        match t {
            Tok::Start { attrs, .. } => {
                if has_class(&attrs, &["ocr_page"]) {
                    finish(&mut line, &mut pages);
                    let mut p = ParsedPage::new(None);
                    p.image = title_image(&attrs);
                    if let Some(b) = title_bbox(&attrs) {
                        p.size = Some((b[2].round() as u32, b[3].round() as u32));
                    }
                    pages.push(p);
                } else if has_class(&attrs, &LINES) {
                    finish(&mut line, &mut pages);
                    line = Some(Line { depth, bbox: title_bbox(&attrs), ..Line::default() });
                } else if has_class(&attrs, &["ocrx_word", "ocr_word"]) {
                    if let Some(l) = line.as_mut() {
                        l.word = Some((depth, String::new()));
                    }
                }
                depth += 1;
            }
            Tok::End(_) => {
                depth = depth.saturating_sub(1);
                if let Some(l) = line.as_mut() {
                    if l.word.as_ref().is_some_and(|(d, _)| *d == depth) {
                        if let Some((_, w)) = l.word.take() {
                            let w = squash(&w);
                            if !w.is_empty() {
                                l.words.push(w);
                            }
                        }
                    }
                    if l.depth == depth {
                        finish(&mut line, &mut pages);
                    }
                }
            }
            Tok::Text(s) => {
                if let Some(l) = line.as_mut() {
                    l.raw.push_str(&s);
                    if let Some((_, w)) = l.word.as_mut() {
                        w.push_str(&s);
                    }
                }
            }
        }
    }
    finish(&mut line, &mut pages);
    if pages.iter().any(|p| p.size.is_none() && p.lines.iter().any(|l| l.bbox.is_some())) {
        warnings.push("an ocr_page has no bbox; line boxes use the manuscript page size".into());
    }
    Ok(pages)
}

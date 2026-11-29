//! PAGE-XML: `Page imageWidth imageHeight imageFilename`, then per `TextLine` the bounding box of
//! its `Coords points` polygon and the text of its own `TextEquiv/Unicode` (word-level and
//! region-level text is ignored). Lines are numbered in document order.
use crate::xml::{attr, tokens, Tok};
use crate::{ParsedLine, ParsedPage, Result};

/// Bounding box of `"x,y x,y ..."`.
pub fn polygon_bbox(points: &str) -> Option<[f64; 4]> {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut any = false;
    for p in points.split_whitespace() {
        let (x, y) = p.split_once(',')?;
        let (x, y) = (x.parse::<f64>().ok()?, y.parse::<f64>().ok()?);
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        any = true;
    }
    (any && b[2] > b[0] && b[3] > b[1]).then_some(b)
}

pub fn parse(bytes: &[u8], warnings: &mut Vec<String>) -> Result<Vec<ParsedPage>> {
    let mut pages: Vec<ParsedPage> = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    // The open line: its box, its text so far, and whether its own Unicode is being read.
    let mut line: Option<(Option<[f64; 4]>, Option<String>)> = None;
    let mut reading = false;
    let mut no_frame = false;
    for t in tokens(bytes, false, "PAGE-XML")? {
        match t {
            Tok::Start { name, attrs } => {
                let parent = stack.last().map(String::as_str).unwrap_or("");
                match name.as_str() {
                    "Page" => {
                        let mut p = ParsedPage::new(None);
                        p.image = attr(&attrs, "imageFilename").map(str::to_string);
                        let dim = |k: &str| attr(&attrs, k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v >= 1.0);
                        match (dim("imageWidth"), dim("imageHeight")) {
                            (Some(w), Some(h)) => p.size = Some((w as u32, h as u32)),
                            _ => no_frame = true,
                        }
                        pages.push(p);
                    }
                    "TextLine" => line = Some((None, None)),
                    "Coords" if parent == "TextLine" => {
                        if let Some(l) = line.as_mut() {
                            l.0 = attr(&attrs, "points").and_then(polygon_bbox);
                        }
                    }
                    "Unicode" if parent == "TextEquiv" && stack.iter().rev().nth(1).map(String::as_str) == Some("TextLine") => {
                        reading = line.as_ref().is_some_and(|l| l.1.is_none());
                        if reading {
                            if let Some(l) = line.as_mut() {
                                l.1 = Some(String::new());
                            }
                        }
                    }
                    _ => {}
                }
                stack.push(name);
            }
            Tok::End(name) => {
                stack.pop();
                match name.as_str() {
                    "Unicode" => reading = false,
                    "TextLine" => {
                        if let (Some((bbox, Some(text))), Some(p)) = (line.take(), pages.last_mut()) {
                            let text = crate::squash(&text);
                            if !text.is_empty() {
                                let n = crate::auto_n(&p.lines);
                                p.lines.push(ParsedLine { n, text, bbox });
                            }
                        }
                    }
                    _ => {}
                }
            }
            Tok::Text(s) if reading => {
                if let Some(Some(buf)) = line.as_mut().map(|l| l.1.as_mut()) {
                    buf.push_str(&s);
                }
            }
            Tok::Text(_) => {}
        }
    }
    if no_frame {
        warnings.push("a Page has no imageWidth/imageHeight; line boxes use the manuscript page size".into());
    }
    Ok(pages)
}

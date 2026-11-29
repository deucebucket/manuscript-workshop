//! ALTO: `Page WIDTH HEIGHT`, `TextLine HPOS VPOS WIDTH HEIGHT` and the `String CONTENT` words
//! joined by spaces (a `HYP` hyphen is appended without a space). Boxes stay in the file's own
//! units (`MeasurementUnit` pixel, mm10 or inch1200) and the page size is the frame they are
//! normalized against, so no conversion is needed; a non-pixel unit is noted as a warning.
use crate::xml::{attr, tokens, Tok};
use crate::{ParsedLine, ParsedPage, Result};

fn f(attrs: &[(String, String)], k: &str) -> Option<f64> {
    attr(attrs, k)?.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn parse(bytes: &[u8], warnings: &mut Vec<String>) -> Result<Vec<ParsedPage>> {
    let mut pages: Vec<ParsedPage> = Vec::new();
    let mut unit = String::new();
    let mut file_name = String::new();
    let mut capture: Option<&'static str> = None;
    let mut line: Option<(Option<[f64; 4]>, String)> = None;
    for t in tokens(bytes, false, "ALTO")? {
        match t {
            Tok::Start { name, attrs } => match name.as_str() {
                "MeasurementUnit" => capture = Some("unit"),
                "fileName" => capture = Some("file"),
                "Page" => {
                    let mut p = ParsedPage::new(attr(&attrs, "ID").map(str::to_string));
                    if let (Some(w), Some(h)) = (f(&attrs, "WIDTH"), f(&attrs, "HEIGHT")) {
                        if w >= 1.0 && h >= 1.0 {
                            p.size = Some((w as u32, h as u32));
                        }
                    }
                    pages.push(p);
                }
                "TextLine" => {
                    let b = match (f(&attrs, "HPOS"), f(&attrs, "VPOS"), f(&attrs, "WIDTH"), f(&attrs, "HEIGHT")) {
                        (Some(x), Some(y), Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some([x, y, x + w, y + h]),
                        _ => None,
                    };
                    line = Some((b, String::new()));
                }
                "String" | "HYP" => {
                    if let (Some((_, text)), Some(c)) = (line.as_mut(), attr(&attrs, "CONTENT")) {
                        if !(name == "String" && c.is_empty()) {
                            if name == "String" && !text.is_empty() {
                                text.push(' ');
                            }
                            text.push_str(c);
                        }
                    }
                }
                _ => {}
            },
            Tok::End(name) => match name.as_str() {
                "MeasurementUnit" | "fileName" => capture = None,
                "TextLine" => {
                    if let (Some((bbox, text)), Some(p)) = (line.take(), pages.last_mut()) {
                        let text = crate::squash(&text);
                        if !text.is_empty() {
                            let n = crate::auto_n(&p.lines);
                            p.lines.push(ParsedLine { n, text, bbox });
                        }
                    }
                }
                _ => {}
            },
            Tok::Text(s) => match capture {
                Some("unit") => unit.push_str(s.trim()),
                Some("file") => file_name.push_str(s.trim()),
                _ => {}
            },
        }
    }
    if pages.len() == 1 && !file_name.is_empty() {
        pages[0].image = Some(file_name.rsplit(['/', '\\']).next().unwrap_or(&file_name).to_string());
    }
    if !unit.is_empty() && !unit.eq_ignore_ascii_case("pixel") {
        warnings.push(format!("ALTO coordinates are in {unit}, not pixels; boxes are normalized against the page size"));
    }
    if pages.iter().any(|p| p.size.is_none() && p.lines.iter().any(|l| l.bbox.is_some())) {
        warnings.push("a Page has no WIDTH/HEIGHT; line boxes use the manuscript page size".into());
    }
    Ok(pages)
}

//! TEI: `<pb n=".." facs=".."/>` starts a page, `<lb n=".."/>` a line, and the text between
//! them is the line (markup stripped, `<choice>` keeps its first reading, `<note>` and the header
//! are skipped). A `facs` that points at a `<zone>` (or `<surface>`) of the `<facsimile>` gives a
//! box (or frame), relative to its surface. Without any `<lb>`, block elements (`p`, `l`, `ab`,
//! `head`, `item`, `div`, `lg`) end a line instead.
use crate::xml::{attr, tokens, Tok};
use crate::{squash, ParsedLine, ParsedPage, Result};
use std::collections::HashMap;

const SKIP: [&str; 4] = ["note", "teiHeader", "facsimile", "fw"];
const BLOCK: [&str; 9] = ["p", "l", "ab", "head", "item", "div", "lg", "row", "cell"];

#[derive(Default)]
struct Surface {
    ox: f64,
    oy: f64,
    w: f64,
    h: f64,
    image: Option<String>,
}

struct Zone {
    surface: usize,
    b: [f64; 4],
}

fn num(attrs: &[(String, String)], k: &str) -> Option<f64> {
    let v = attr(attrs, k)?.trim();
    v.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<f64>().ok().filter(|v| v.is_finite())
}

fn corners(a: &[(String, String)]) -> Option<[f64; 4]> {
    Some([num(a, "ulx")?, num(a, "uly")?, num(a, "lrx")?, num(a, "lry")?])
}

#[derive(Default)]
struct Facs {
    surfaces: Vec<Surface>,
    by_id: HashMap<String, usize>,
    zones: HashMap<String, Zone>,
    has_lb: bool,
}

fn scan(toks: &[Tok]) -> Facs {
    let mut f = Facs::default();
    for t in toks {
        let Tok::Start { name, attrs } = t else { continue };
        match name.as_str() {
            "lb" => f.has_lb = true,
            "surface" => {
                let mut s = Surface::default();
                if let Some(b) = corners(attrs) {
                    (s.ox, s.oy, s.w, s.h) = (b[0], b[1], b[2] - b[0], b[3] - b[1]);
                }
                f.surfaces.push(s);
                if let Some(id) = attr(attrs, "id") {
                    f.by_id.insert(id.to_string(), f.surfaces.len() - 1);
                }
            }
            "graphic" if !f.surfaces.is_empty() => {
                let s = f.surfaces.last_mut().expect("checked");
                s.image = s.image.take().or_else(|| attr(attrs, "url").map(|u| u.rsplit('/').next().unwrap_or(u).to_string()));
                if s.w <= 0.0 || s.h <= 0.0 {
                    (s.w, s.h) = (num(attrs, "width").unwrap_or(0.0), num(attrs, "height").unwrap_or(0.0));
                }
            }
            "zone" if !f.surfaces.is_empty() => {
                if let (Some(id), Some(b)) = (attr(attrs, "id"), corners(attrs)) {
                    f.zones.insert(id.to_string(), Zone { surface: f.surfaces.len() - 1, b });
                }
            }
            _ => {}
        }
    }
    f
}

struct Builder<'a> {
    facs: &'a Facs,
    pages: Vec<ParsedPage>,
    line: Option<(Option<String>, Option<String>)>, // (n, facs)
    buf: String,
}

fn first_ref(v: &str) -> &str {
    v.split_whitespace().next().unwrap_or("")
}

impl Builder<'_> {
    fn page(&mut self) -> &mut ParsedPage {
        if self.pages.is_empty() {
            self.pages.push(ParsedPage::new(None));
        }
        self.pages.last_mut().expect("non-empty")
    }

    fn set_frame(&mut self, surface: usize) {
        let s = &self.facs.surfaces[surface];
        let (w, h, image) = (s.w, s.h, s.image.clone());
        let p = self.page();
        if p.size.is_none() && w >= 1.0 && h >= 1.0 {
            p.size = Some((w as u32, h as u32));
        }
        if p.image.is_none() {
            p.image = image;
        }
    }

    fn new_page(&mut self, attrs: &[(String, String)]) {
        self.flush();
        let id = attr(attrs, "n").or_else(|| attr(attrs, "id")).map(squash).filter(|s| !s.is_empty());
        self.pages.push(ParsedPage::new(id));
        if let Some(f) = attr(attrs, "facs").map(first_ref).filter(|f| !f.is_empty()) {
            match f.strip_prefix('#') {
                Some(r) => {
                    if let Some(&s) = self.facs.by_id.get(r) {
                        self.set_frame(s);
                    } else if let Some(z) = self.facs.zones.get(r) {
                        self.set_frame(z.surface);
                    }
                }
                None => self.page().image = Some(f.rsplit('/').next().unwrap_or(f).to_string()),
            }
        }
    }

    fn start_line(&mut self, n: Option<String>, facs: Option<String>) {
        self.flush();
        self.line = Some((n, facs));
    }

    fn flush(&mut self) {
        let text = squash(&std::mem::take(&mut self.buf));
        let Some((n, facs)) = self.line.take() else { return };
        if text.is_empty() {
            return;
        }
        let zone = facs.as_deref().map(first_ref).and_then(|f| f.strip_prefix('#')).and_then(|r| self.facs.zones.get(r));
        let mut bbox = None;
        if let Some(z) = zone {
            self.set_frame(z.surface);
            let s = &self.facs.surfaces[z.surface];
            bbox = Some([z.b[0] - s.ox, z.b[1] - s.oy, z.b[2] - s.ox, z.b[3] - s.oy]);
        }
        let p = self.page();
        let n = n.unwrap_or_else(|| crate::auto_n(&p.lines));
        p.lines.push(ParsedLine { n, text, bbox });
    }

    fn text(&mut self, t: &str) {
        if self.line.is_none() && !t.trim().is_empty() {
            self.line = Some((None, None));
        }
        if self.line.is_some() {
            self.buf.push_str(t);
        }
    }
}

pub fn parse(bytes: &[u8], warnings: &mut Vec<String>) -> Result<Vec<ParsedPage>> {
    let toks = tokens(bytes, false, "TEI")?;
    let facs = scan(&toks);
    let mut b = Builder { facs: &facs, pages: Vec::new(), line: None, buf: String::new() };
    let mut stack: Vec<(String, bool)> = Vec::new(); // (name, first child of a choice seen)
    let (mut skip_at, mut in_text) = (None::<usize>, false);
    for t in &toks {
        match t {
            Tok::Start { name, attrs } => {
                if skip_at.is_none() {
                    let depth = stack.len();
                    if let Some((pn, seen)) = stack.last_mut() {
                        if pn == "choice" {
                            if *seen {
                                skip_at = Some(depth);
                            }
                            *seen = true;
                        }
                    }
                    if skip_at.is_none() && SKIP.contains(&name.as_str()) {
                        skip_at = Some(stack.len());
                    }
                }
                if skip_at.is_none() {
                    match name.as_str() {
                        "text" => in_text = true,
                        "pb" if in_text => b.new_page(attrs),
                        "lb" if in_text => b.start_line(attr(attrs, "n").map(squash).filter(|s| !s.is_empty()), attr(attrs, "facs").map(str::to_string)),
                        n if in_text && !facs.has_lb && BLOCK.contains(&n) => b.flush(),
                        _ => {}
                    }
                }
                stack.push((name.clone(), false));
            }
            Tok::End(name) => {
                stack.pop();
                if skip_at == Some(stack.len()) {
                    skip_at = None;
                } else if skip_at.is_none() && in_text && !facs.has_lb && BLOCK.contains(&name.as_str()) {
                    b.flush();
                }
            }
            Tok::Text(s) if skip_at.is_none() && in_text => b.text(s),
            Tok::Text(_) => {}
        }
    }
    b.flush();
    if !in_text {
        warnings.push("no <text> element found".into());
    }
    Ok(b.pages)
}

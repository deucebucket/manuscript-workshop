//! CSV and TSV with a header row. Column synonyms (case-insensitive):
//! page: `page folio page_id leaf`; line: `line n line_id line_no`; text: `text transcription
//! transcript content`; box: `x y w h` or `x0 y0 x1 y1`; optional frame `page_width page_height`.
use crate::{decode, Format, ParsedLine, ParsedPage, Result, TextError};

const PAGE: [&str; 6] = ["page", "folio", "page_id", "pageid", "leaf", "page_label"];
const LINE: [&str; 6] = ["line", "n", "line_id", "lineno", "line_no", "line_number"];
const TEXT: [&str; 5] = ["text", "transcription", "transcript", "content", "reading"];
const FW: [&str; 3] = ["page_width", "image_width", "frame_width"];
const FH: [&str; 3] = ["page_height", "image_height", "frame_height"];

/// Split into rows of cells (RFC 4180 quoting; a quoted cell may hold the delimiter and newlines).
pub fn rows(text: &str, delim: u8) -> Vec<Vec<String>> {
    let d = delim as char;
    let (mut rows, mut row, mut cell) = (Vec::new(), Vec::new(), String::new());
    let (mut quoted, mut chars) = (false, text.chars().peekable());
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' if cell.is_empty() || quoted => quoted = !quoted,
            c if c == d && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    rows
}

fn find(header: &[String], names: &[&str]) -> Option<usize> {
    header.iter().position(|h| names.contains(&h.trim().to_ascii_lowercase().as_str()))
}

struct Cols {
    page: Option<usize>,
    line: Option<usize>,
    text: usize,
    boxes: Option<([usize; 4], bool)>, // columns, is x0y0x1y1
    fw: Option<usize>,
    fh: Option<usize>,
}

fn cols(header: &[String]) -> Option<Cols> {
    let text = find(header, &TEXT)?;
    let four = |n: [&[&str]; 4]| Some([find(header, n[0])?, find(header, n[1])?, find(header, n[2])?, find(header, n[3])?]);
    let boxes = four([&["x0", "xmin", "left"], &["y0", "ymin", "top"], &["x1", "xmax", "right"], &["y1", "ymax", "bottom"]])
        .map(|c| (c, true))
        .or_else(|| four([&["x", "left"], &["y", "top"], &["w", "width"], &["h", "height"]]).map(|c| (c, false)));
    Some(Cols { page: find(header, &PAGE), line: find(header, &LINE), text, boxes, fw: find(header, &FW), fh: find(header, &FH) })
}

/// Content check for detection: a header with a text column and a page or line column.
/// An unrecognised header counts only when the extension says `csv`/`tsv` and the first rows have
/// a consistent number of columns.
pub fn sniff(head: &str, ext: Option<&str>) -> Option<Format> {
    let first = head.lines().find(|l| !l.trim().is_empty())?;
    for (delim, f) in [(b'\t', Format::Tsv), (b',', Format::Csv)] {
        let hdr = rows(first, delim).into_iter().next().unwrap_or_default();
        if hdr.len() > 1 && cols(&hdr).is_some_and(|c| c.page.is_some() || c.line.is_some()) {
            return Some(f);
        }
    }
    let (delim, f) = match ext? {
        "csv" => (b',', Format::Csv),
        "tsv" | "tab" => (b'\t', Format::Tsv),
        _ => return None,
    };
    let rs = rows(&head.lines().take(5).collect::<Vec<_>>().join("\n"), delim);
    (rs.len() > 1 && rs[0].len() > 1 && rs.iter().all(|r| r.len() == rs[0].len())).then_some(f)
}

pub fn parse(bytes: &[u8], delim: u8, warnings: &mut Vec<String>) -> Result<Vec<ParsedPage>> {
    let fmt = if delim == b'\t' { "tsv" } else { "csv" };
    let all = rows(&decode(bytes), delim);
    let Some((header, body)) = all.split_first() else { return Ok(Vec::new()) };
    let c = cols(header).ok_or_else(|| TextError::Parse { format: fmt, msg: "no text column (text, transcription, ...)".into() })?;
    fn cell(r: &[String], i: usize) -> &str {
        r.get(i).map(|s| s.trim()).unwrap_or("")
    }
    let num = |r: &[String], i: usize| cell(r, i).parse::<f64>().ok().filter(|v| v.is_finite());
    let mut pages: Vec<ParsedPage> = Vec::new();
    let mut bad_boxes = 0usize;
    for r in body {
        let text = cell(r, c.text);
        if text.is_empty() {
            continue;
        }
        let id = c.page.map(|i| cell(r, i).to_string()).filter(|s| !s.is_empty());
        let at = match pages.iter().position(|p| p.id == id) {
            Some(i) => i,
            None => {
                pages.push(ParsedPage::new(id));
                pages.len() - 1
            }
        };
        let page = &mut pages[at];
        if page.size.is_none() {
            if let (Some(w), Some(h)) = (c.fw.and_then(|i| num(r, i)), c.fh.and_then(|i| num(r, i))) {
                if w >= 1.0 && h >= 1.0 {
                    page.size = Some((w as u32, h as u32));
                }
            }
        }
        let bbox = c.boxes.and_then(|(ix, two_corner)| {
            let v: Option<Vec<f64>> = ix.iter().map(|&i| num(r, i)).collect();
            let v = v?;
            let b = if two_corner { [v[0], v[1], v[2], v[3]] } else { [v[0], v[1], v[0] + v[2], v[1] + v[3]] };
            (b[2] > b[0] && b[3] > b[1]).then_some(b)
        });
        if c.boxes.is_some() && bbox.is_none() {
            bad_boxes += 1;
        }
        let n = c.line.map(|i| cell(r, i).to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| crate::auto_n(&page.lines));
        page.lines.push(ParsedLine { n, text: text.to_string(), bbox });
    }
    if bad_boxes > 0 {
        warnings.push(format!("{bad_boxes} row(s) have a missing or empty box"));
    }
    for p in &mut pages {
        let boxes: Vec<&[f64; 4]> = p.lines.iter().filter_map(|l| l.bbox.as_ref()).collect();
        p.normalized = p.size.is_none() && !boxes.is_empty() && boxes.iter().all(|b| b.iter().all(|v| (0.0..=1.0).contains(v)));
    }
    Ok(pages)
}

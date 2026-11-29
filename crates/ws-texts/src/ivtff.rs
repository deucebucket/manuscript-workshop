//! IVTFF transliteration files (lines tagged with page and line locators).
//!
//! * `# ...` lines (and `#=IVTFF ...` headers) are comments and are skipped.
//! * A page header is `<f1r>` (optionally followed by `<! ...>` page variables): starts a page.
//! * A line is `<f1r.1,@P0>   text`: page, `.`, line number, then an optional locator code after
//!   `,` (IVTFF 2.x) or `;` (older files: the transcriber code, e.g. `<f1r.1;H>`). The code is kept
//!   out of the text. The older plain form `<f1r.1>` is accepted too.
//! * In the text, `{...}` comments and `<...>` inline markup (`<!...>` comments, `<->`, `<$>`,
//!   `<%>` and similar) are removed. Everything else stays as written: `.` and `,` (word spaces),
//!   `!` and `%` (fillers for an unreadable or missing character) and `@123;` extended-character
//!   codes are part of the transliteration and are not interpreted.
//! * If a file holds several transcribers' versions of the same line (several `;` codes), only the
//!   first code's lines are kept and a warning says so.
use crate::{decode, squash, ParsedLine, ParsedPage};

enum Row<'a> {
    Header(&'a str),
    Line { page: &'a str, n: &'a str, code: Option<&'a str>, text: String },
}

fn id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn clean(text: &str) -> String {
    let (mut out, mut brace, mut angle) = (String::new(), 0usize, false);
    for c in text.chars() {
        match c {
            '{' => brace += 1,
            '}' if brace > 0 => brace -= 1,
            '<' if brace == 0 => angle = true,
            '>' if angle => angle = false,
            c if brace == 0 && !angle => out.push(c),
            _ => {}
        }
    }
    squash(&out)
}

fn row(line: &str) -> Option<Row<'_>> {
    let rest = line.trim_start().strip_prefix('<')?;
    let end = rest.find('>')?;
    let (inner, after) = (&rest[..end], &rest[end + 1..]);
    let (loc, code) = match inner.find([',', ';']) {
        Some(i) => (&inner[..i], Some(&inner[i + 1..])),
        None => (inner, None),
    };
    match loc.split_once('.') {
        Some((p, n)) if id_ok(p) && id_ok(n) => {
            let code = code.filter(|_| inner.contains(';')).filter(|c| !c.is_empty());
            Some(Row::Line { page: p, n, code, text: clean(after) })
        }
        None if code.is_none() && id_ok(loc) && (after.trim().is_empty() || after.trim_start().starts_with("<!")) => Some(Row::Header(loc)),
        _ => None,
    }
}

/// Content check for detection.
pub fn looks_like(head: &str) -> bool {
    if head.contains("</") {
        return false;
    }
    let (mut lines, mut headers, mut other) = (0usize, 0usize, 0usize);
    for l in head.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).take(300) {
        match row(l) {
            Some(Row::Line { .. }) => lines += 1,
            Some(Row::Header(_)) => headers += 1,
            None => other += 1,
        }
    }
    lines > 0 && other * 2 <= lines + headers
}

pub fn parse(bytes: &[u8], warnings: &mut Vec<String>) -> Vec<ParsedPage> {
    let text = decode(bytes);
    let rows: Vec<Row<'_>> = text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(row).collect();
    let skipped = text.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).count() - rows.len();
    if skipped > 0 {
        warnings.push(format!("{skipped} line(s) without a locator were skipped"));
    }
    let first_code = rows.iter().find_map(|r| match r {
        Row::Line { code: Some(c), .. } => Some(*c),
        _ => None,
    });
    let multi = rows.iter().any(|r| matches!(r, Row::Line { code: Some(c), .. } if Some(*c) != first_code));
    if multi {
        warnings.push(format!("several transcribers' codes found; kept only {:?}", first_code.unwrap_or("")));
    }
    let mut pages: Vec<ParsedPage> = Vec::new();
    let open = |id: &str, pages: &mut Vec<ParsedPage>| match pages.last() {
        Some(p) if p.id.as_deref() == Some(id) => {}
        _ => pages.push(ParsedPage::new(Some(id.to_string()))),
    };
    for r in rows {
        match r {
            Row::Header(id) => open(id, &mut pages),
            Row::Line { page, n, code, text } => {
                if multi && code != first_code {
                    continue;
                }
                open(page, &mut pages);
                if !text.is_empty() {
                    if let Some(p) = pages.last_mut() {
                        p.lines.push(ParsedLine { n: n.to_string(), text, bbox: None });
                    }
                }
            }
        }
    }
    pages
}

//! Plain text: one line per line. Pages split at form feeds or at marker lines
//! `--- page <label> ---`; with neither, one page. Blank lines are dropped.
use crate::{decode, ParsedLine, ParsedPage};

/// The label of a `--- page <label> ---` marker line.
fn marker(line: &str) -> Option<String> {
    let t = line.trim();
    let inner = t.strip_prefix("---")?.strip_suffix("---")?.trim();
    let label = inner.strip_prefix("page")?;
    if !label.is_empty() && !label.starts_with(char::is_whitespace) {
        return None;
    }
    Some(label.trim().to_string())
}

pub fn parse(bytes: &[u8], _warnings: &mut Vec<String>) -> Vec<ParsedPage> {
    let text = decode(bytes);
    let mut pages: Vec<ParsedPage> = Vec::new();
    let mut cur = ParsedPage::new(None);
    for (i, chunk) in text.split('\x0c').enumerate() {
        if i > 0 {
            pages.push(std::mem::replace(&mut cur, ParsedPage::new(None)));
        }
        for line in chunk.lines() {
            if let Some(label) = marker(line) {
                pages.push(std::mem::replace(&mut cur, ParsedPage::new((!label.is_empty()).then_some(label))));
                continue;
            }
            let t = line.trim();
            if !t.is_empty() {
                let n = crate::auto_n(&cur.lines);
                cur.lines.push(ParsedLine { n, text: t.to_string(), bbox: None });
            }
        }
    }
    pages.push(cur);
    pages
}

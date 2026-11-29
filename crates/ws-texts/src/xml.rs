//! A small, safe XML/HTML tokenizer over `quick-xml`: local names, owned attributes, text with
//! character references decoded. Document type declarations are refused (no DTD, no entity
//! definitions, so no external entity or entity-expansion attack); an unknown `&name;` is dropped.
use crate::{Result, TextError};
use quick_xml::events::Event;
use quick_xml::Reader;

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Start { name: String, attrs: Vec<(String, String)> },
    End(String),
    Text(String),
}

pub fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

const VOID: [&str; 11] = ["br", "meta", "link", "img", "hr", "input", "area", "base", "col", "embed", "wbr"];

fn local(raw: &[u8], lower: bool) -> String {
    let s = String::from_utf8_lossy(raw);
    let l = s.rsplit(':').next().unwrap_or("");
    if lower {
        l.to_ascii_lowercase()
    } else {
        l.to_string()
    }
}

fn entity(name: &str) -> Option<String> {
    let c = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let n = name.strip_prefix('#')?;
            let v = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(v)?
        }
    };
    Some(c.to_string())
}

/// Replace character references in an attribute value; unknown references are kept literally.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        match rest.find(';').and_then(|j| entity(&rest[1..j]).map(|e| (j, e))) {
            Some((j, e)) => {
                out.push_str(&e);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Tokenize. `html` allows a plain `<!DOCTYPE html>`, void elements and unmatched end tags (hOCR).
pub fn tokens(bytes: &[u8], html: bool, format: &'static str) -> Result<Vec<Tok>> {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let mut reader = Reader::from_reader(bytes);
    {
        let c = reader.config_mut();
        c.check_end_names = !html;
        c.allow_unmatched_ends = html;
    }
    let perr = |e: quick_xml::Error| TextError::Parse { format, msg: e.to_string() };
    let mut out = Vec::new();
    loop {
        let ev = reader.read_event().map_err(perr)?;
        match ev {
            Event::Eof => break,
            Event::DocType(d) => {
                let t = String::from_utf8_lossy(&d).to_ascii_lowercase();
                if !html || t.contains('[') || t.contains("entity") {
                    return Err(TextError::Dtd);
                }
            }
            Event::Start(e) => push_start(&mut out, &e, html, false),
            Event::Empty(e) => push_start(&mut out, &e, html, true),
            Event::End(e) => out.push(Tok::End(local(e.name().as_ref(), html))),
            Event::Text(t) => out.push(Tok::Text(String::from_utf8_lossy(&t).into_owned())),
            Event::CData(t) => out.push(Tok::Text(String::from_utf8_lossy(&t).into_owned())),
            Event::GeneralRef(r) => {
                if let Some(s) = entity(&String::from_utf8_lossy(&r)) {
                    out.push(Tok::Text(s));
                }
            }
            _ => {}
        }
        if out.len() > 8_000_000 {
            return Err(TextError::Parse { format, msg: "document has too many nodes".into() });
        }
    }
    Ok(out)
}

fn push_start(out: &mut Vec<Tok>, e: &quick_xml::events::BytesStart<'_>, html: bool, empty: bool) {
    let name = local(e.name().as_ref(), html);
    let mut attrs = Vec::new();
    for a in e.attributes().with_checks(false).flatten() {
        attrs.push((local(a.key.as_ref(), html), unescape(&String::from_utf8_lossy(&a.value))));
    }
    let close = empty || (html && VOID.contains(&name.as_str()));
    out.push(Tok::Start { name: name.clone(), attrs });
    if close {
        out.push(Tok::End(name));
    }
}

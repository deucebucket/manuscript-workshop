//! How to line a text's pages up with a manuscript's when their ids do not say: by order from a
//! chosen start page, or through an explicit map. Also the suggestion a preview makes when the
//! automatic alignment leaves pages over.
use crate::align::norm_label;
use crate::ParsedText;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::str::FromStr;
use ws_core::Page;

/// How pages are matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlignMode {
    /// By page label, else image file name, else by order when the counts are equal.
    #[default]
    Auto,
    /// The n-th text page goes to the n-th manuscript page from the start page.
    Order,
    /// Only the pairs in the map.
    Map,
}

impl FromStr for AlignMode {
    type Err = String;
    fn from_str(s: &str) -> Result<AlignMode, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(AlignMode::Auto),
            "order" => Ok(AlignMode::Order),
            "map" => Ok(AlignMode::Map),
            other => Err(format!("unknown alignment {other:?} (auto, order, map)")),
        }
    }
}

/// The alignment a caller asks for. The default is [`AlignMode::Auto`]. Deserializes from the
/// fields `align`, `start` and `map` so a request body can carry them flat.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AlignOptions {
    pub align: AlignMode,
    /// For `order`: the manuscript page the first text page goes to (a page id, a label such as
    /// `12r`, or `#n` for the n-th page). Default: the first page.
    pub start: Option<String>,
    /// For `map`: text page (its id, or `#n` for the n-th text page) to manuscript page.
    /// A map given without `align` means `align: map`.
    #[serde(deserialize_with = "map_or_text")]
    pub map: BTreeMap<String, String>,
}

impl AlignOptions {
    /// Options from the loose strings a command line or query string carries. `map` is the text
    /// of a map ([`parse_map`]) or a JSON object.
    pub fn from_parts(align: Option<&str>, start: Option<&str>, map: Option<&str>) -> Result<AlignOptions, String> {
        let align = align.map(AlignMode::from_str).transpose()?.unwrap_or_default();
        let start = start.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let map = match map.map(str::trim).filter(|m| !m.is_empty()) {
            None => BTreeMap::new(),
            Some(m) if m.starts_with('{') => json_map(&serde_json::from_str(m).map_err(|e| format!("map: {e}"))?)?,
            Some(m) => parse_map(m)?,
        };
        Ok(AlignOptions { align, start, map })
    }

    pub fn is_default(&self) -> bool {
        *self == AlignOptions::default()
    }

    /// The mode in force: a map without an explicit mode is a map alignment.
    pub fn mode(&self) -> AlignMode {
        if self.align == AlignMode::Auto && !self.map.is_empty() {
            AlignMode::Map
        } else {
            self.align
        }
    }
}

fn json_map(v: &Value) -> Result<BTreeMap<String, String>, String> {
    let obj = v.as_object().ok_or("map must be an object of text page to manuscript page")?;
    obj.iter()
        .map(|(k, v)| match v {
            Value::String(s) => Ok((k.clone(), s.clone())),
            Value::Number(n) => Ok((k.clone(), n.to_string())),
            _ => Err(format!("map: the value for {k:?} must be a page name")),
        })
        .collect()
}

fn map_or_text<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(Value::String(s)) => parse_map(&s).map_err(serde::de::Error::custom),
        Some(v) => json_map(&v).map_err(serde::de::Error::custom),
    }
}

/// A `#` line is a comment unless it is an entry for `#n` (the n-th text page).
fn is_comment(line: &str) -> bool {
    line.strip_prefix('#').is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// Entries `from,to` / `from=to` / `from<TAB>to`, one per line or separated by `;`. Blank lines
/// and `#` comments are skipped, and so is a header row (`parsed,page`).
pub fn parse_map(text: &str) -> Result<BTreeMap<String, String>, String> {
    const HEAD_FROM: [&str; 6] = ["parsed", "from", "text", "source", "id", "page"];
    const HEAD_TO: [&str; 7] = ["page", "manuscript", "to", "target", "manuscript_page", "folio", "leaf"];
    let mut out = BTreeMap::new();
    let entries = text.lines().flat_map(|l| l.split(';')).map(str::trim).filter(|l| !l.is_empty() && !is_comment(l));
    for (i, entry) in entries.enumerate() {
        let (from, to) = entry.split_once(['=', ',', '\t']).ok_or_else(|| format!("map entry {entry:?} is not `from,to`"))?;
        let unquote = |s: &str| s.trim().trim_matches('"').trim().to_string();
        let (from, to) = (unquote(from), unquote(to));
        if from.is_empty() || to.is_empty() {
            return Err(format!("map entry {entry:?} has an empty side"));
        }
        if i == 0 && HEAD_FROM.contains(&from.to_lowercase().as_str()) && HEAD_TO.contains(&to.to_lowercase().as_str()) {
            continue;
        }
        if out.insert(from.clone(), to).is_some() {
            return Err(format!("map names {from:?} twice"));
        }
    }
    Ok(out)
}

/// Pages in reading order (the order the manuscript lists them in).
pub(crate) fn sorted(pages: &[Page]) -> Vec<&Page> {
    let mut v: Vec<&Page> = pages.iter().collect();
    v.sort_by(|a, b| (a.order, &a.page).cmp(&(b.order, &b.page)));
    v
}

/// The index in `sorted` of the page `spec` names: its id, its label, a label read the way
/// alignment reads labels (`Fol. 12R` is `12r`), `#n` for the n-th page, or a bare `n` that no
/// label matches.
pub(crate) fn resolve_page(spec: &str, sorted: &[&Page]) -> Option<usize> {
    let spec = spec.trim();
    let exact = |f: &dyn Fn(&Page) -> bool| sorted.iter().position(|p| f(p));
    exact(&|p| p.page == spec)
        .or_else(|| exact(&|p| p.label.trim() == spec))
        .or_else(|| exact(&|p| p.page.eq_ignore_ascii_case(spec) || p.label.trim().eq_ignore_ascii_case(spec)))
        .or_else(|| {
            let key = norm_label(spec);
            (!key.is_empty()).then(|| exact(&|p| norm_label(&p.label) == key || norm_label(&p.page) == key)).flatten()
        })
        .or_else(|| {
            let n: usize = spec.strip_prefix('#').unwrap_or(spec).parse().ok()?;
            (1..=sorted.len()).contains(&n).then(|| n - 1)
        })
}

/// The index of the text page `key` names: its id as alignment reads ids, else `#n`/`n` (1-based).
fn resolve_text_page(key: &str, parsed: &ParsedText) -> Option<usize> {
    let want = norm_label(key);
    let by_id = (!want.is_empty()).then(|| parsed.pages.iter().position(|p| p.id.as_deref().is_some_and(|id| norm_label(id) == want))).flatten();
    by_id.or_else(|| {
        let n: usize = key.trim().strip_prefix('#').unwrap_or(key.trim()).parse().ok()?;
        (1..=parsed.pages.len()).contains(&n).then(|| n - 1)
    })
}

/// Pairs `(text page, manuscript page index)` and the problems met.
pub(crate) fn by_order(parsed: &ParsedText, sorted: &[&Page], opts: &AlignOptions) -> (Vec<(usize, usize)>, Vec<String>) {
    let mut warnings = Vec::new();
    let start = match opts.start.as_deref() {
        None => 0,
        Some(s) => resolve_page(s, sorted).unwrap_or_else(|| {
            warnings.push(format!("start page {s:?} is not a page of the manuscript; starting at the first page"));
            0
        }),
    };
    let room = sorted.len().saturating_sub(start);
    if parsed.pages.len() > room {
        warnings.push(format!("{} text page(s) but only {room} manuscript page(s) from the start page on; the rest match nothing", parsed.pages.len()));
    }
    ((0..parsed.pages.len().min(room)).map(|i| (i, start + i)).collect(), warnings)
}

pub(crate) fn by_map(parsed: &ParsedText, sorted: &[&Page], opts: &AlignOptions) -> (Vec<(usize, usize)>, Vec<String>) {
    let mut warnings = Vec::new();
    let (mut pairs, mut used_text, mut used_page) = (Vec::new(), vec![false; parsed.pages.len()], vec![false; sorted.len()]);
    for (from, to) in &opts.map {
        let (i, j) = (resolve_text_page(from, parsed), resolve_page(to, sorted));
        let (Some(i), Some(j)) = (i, j) else {
            warnings.push(format!("map entry {from} -> {to}: no such {}", if i.is_none() { "text page" } else { "manuscript page" }));
            continue;
        };
        if std::mem::replace(&mut used_text[i], true) || std::mem::replace(&mut used_page[j], true) {
            warnings.push(format!("map entry {from} -> {to}: the text page or the manuscript page is already mapped"));
            continue;
        }
        pairs.push((i, j));
    }
    pairs.sort_unstable();
    (pairs, warnings)
}

/// What a preview offers when pages are left over: align by order from the start page that
/// agrees best with the page numbering.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlignSuggestion {
    /// Always `order`.
    pub align: AlignMode,
    /// The manuscript page id to start at: pass it as `start`.
    pub start: String,
    pub start_label: String,
    /// How many text pages would be matched.
    pub would_match: usize,
    /// Whether the text's own page ids or numbers support this start (else it is just the first page).
    pub from_numbering: bool,
    pub message: String,
}

fn leading_number(s: &str) -> Option<u64> {
    let digits: String = norm_label(s).chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Points for text page `i` sitting on manuscript page `p`: 2 for the same label, 1 for the same number.
fn similarity(id: &str, p: &Page) -> u32 {
    let key = norm_label(id);
    if !key.is_empty() && (key == norm_label(&p.label) || key == norm_label(&p.page)) {
        return 2;
    }
    match (leading_number(id), leading_number(&p.label).or_else(|| leading_number(&p.page))) {
        (Some(a), Some(b)) if a == b => 1,
        _ => 0,
    }
}

/// Suggest `align by order from <page>` for `parsed`, or `None` when there is nothing to suggest
/// (no pages, or everything is matched already).
pub(crate) fn suggest(parsed: &ParsedText, pages: &[Page], matched: usize) -> Option<AlignSuggestion> {
    let sorted = sorted(pages);
    let (n, m) = (parsed.pages.len(), sorted.len());
    if n == 0 || m == 0 || matched >= n {
        return None;
    }
    // The first text page that has an id or a number anchors the guess: the earliest manuscript
    // page that carries the same label (best), or the same number.
    let anchor = parsed.pages.iter().enumerate().find_map(|(i, p)| {
        let id = p.id.as_deref()?;
        let pick = |want: u32| sorted.iter().position(|pg| similarity(id, pg) == want);
        pick(2).or_else(|| pick(1)).map(|j| (i, j))
    });
    let (best, top) = anchor.map_or((0, 0), |(i, j)| (j.saturating_sub(i), 1));
    let page = sorted[best];
    let would_match = n.min(m - best);
    let message = format!("{n} text page(s), {m} manuscript page(s): align by order starting at {}?", page.label);
    Some(AlignSuggestion { align: AlignMode::Order, start: page.page.clone(), start_label: page.label.clone(), would_match, from_numbering: top > 0, message })
}

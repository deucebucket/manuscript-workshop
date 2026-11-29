//! Digital Scriptorium, through its SPARQL query service.
//!
//! - Endpoint: `GET https://catalog.digital-scriptorium.org/query/sparql?query=...`
//!   (a Wikibase query service; answers `application/sparql-results+json`).
//! - Documentation: <https://digital-scriptorium.org/help/querying-ds-linked-data/>
//!   and the prefixes and examples at
//!   <https://catalog.digital-scriptorium.org/wiki/DS_Catalog:SPARQL_Query_Service/example_queries>.
//!
//! Data model used (properties of the DS Wikibase, `wdt:` direct claims):
//! on a catalogue record `P10` title as recorded, `P41` IIIF manifest,
//! `P23` production date as recorded, `P21` language as recorded, `P3`
//! described manuscript; on its manuscript `P2` holding; on the holding
//! `P5` institution as recorded, `P8` shelfmark, `P9` link to the
//! institution's record. Every word of the query must occur in the title
//! (case-insensitive). The language filter applies to `P21`; the date
//! filter is not applied (dates are free text). The catalogue's data is
//! openly licensed; the images follow each holding institution's terms, so
//! `licence` stays empty.
use super::url_with;
use crate::{Hit, Http, Query, Source, SourceError};
use serde_json::Value;

pub const ID: &str = "digital-scriptorium";
const NAME: &str = "Digital Scriptorium";
const PREFIX: &str = "PREFIX wdt: <https://catalog.digital-scriptorium.org/prop/direct/>\n";

pub struct DigitalScriptorium {
    base: String,
}

impl DigitalScriptorium {
    pub fn new() -> DigitalScriptorium {
        DigitalScriptorium::with_base("https://catalog.digital-scriptorium.org")
    }

    pub fn with_base(base: impl Into<String>) -> DigitalScriptorium {
        DigitalScriptorium { base: base.into() }
    }
}

impl Default for DigitalScriptorium {
    fn default() -> Self {
        DigitalScriptorium::new()
    }
}

/// `s` as the inside of a SPARQL string literal (lower case, quotes and backslashes escaped,
/// control characters dropped).
fn literal(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .flat_map(|c| match c {
            '"' | '\\' => vec!['\\', c],
            _ => c.to_lowercase().collect(),
        })
        .collect()
}

/// The SPARQL text for `q`.
pub fn sparql(q: &Query) -> String {
    let (page, per_page) = q.bounded();
    let contains = |var: &str, text: &str| {
        text.split_whitespace().take(6).map(|w| format!("CONTAINS(LCASE(STR({var})), \"{}\")", literal(w))).collect::<Vec<_>>().join(" && ")
    };
    let title = contains("?title", &q.text);
    let title_filter = if title.is_empty() { String::new() } else { format!("  FILTER({title})\n") };
    let language = match q.filters.language.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) => format!("  ?rec wdt:P21 ?lang .\n  FILTER({})\n", contains("?lang", l)),
        None => String::new(),
    };
    format!(
        "{PREFIX}SELECT DISTINCT ?rec ?title ?inst ?shelf ?link ?manifest ?date WHERE {{\n  ?rec wdt:P41 ?manifest ; wdt:P10 ?title .\n{title_filter}{language}  OPTIONAL {{ ?rec wdt:P3 ?ms . ?ms wdt:P2 ?h .\n    OPTIONAL {{ ?h wdt:P5 ?inst }} OPTIONAL {{ ?h wdt:P8 ?shelf }} OPTIONAL {{ ?h wdt:P9 ?link }} }}\n  OPTIONAL {{ ?rec wdt:P23 ?date }}\n}} ORDER BY ?rec LIMIT {per_page} OFFSET {}",
        (page - 1) * per_page
    )
}

/// Hits in a SPARQL JSON result of [`sparql`].
pub fn parse(v: &Value) -> Result<Vec<Hit>, SourceError> {
    let rows = v["results"]["bindings"].as_array().ok_or_else(|| SourceError::Parse("no `results.bindings` array".into()))?;
    let mut hits = Vec::new();
    for row in rows {
        let get = |k: &str| row[k]["value"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let Some(manifest_url) = get("manifest") else { continue };
        hits.push(Hit {
            source: ID.into(),
            title: get("title").unwrap_or_else(|| "(untitled)".into()),
            institution: get("inst"),
            shelfmark: get("shelf"),
            date: get("date"),
            licence: None,
            thumbnail: None,
            manifest_url,
            landing_url: get("link").or_else(|| get("rec")),
        });
    }
    Ok(hits)
}

#[async_trait::async_trait]
impl Source for DigitalScriptorium {
    fn id(&self) -> &str {
        ID
    }
    fn name(&self) -> &str {
        NAME
    }
    async fn search(&self, q: &Query, http: &Http) -> Result<Vec<Hit>, SourceError> {
        let url = url_with(&format!("{}/query/sparql", self.base), &[("query", sparql(q))])?;
        parse(&http.get_json_as(&url, "application/sparql-results+json").await?)
    }
}

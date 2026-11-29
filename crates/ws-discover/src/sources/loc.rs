//! Library of Congress, through the loc.gov JSON API.
//!
//! - Endpoint: `GET https://www.loc.gov/manuscripts/?fo=json&q=...`, the
//!   JSON view of the Manuscripts format page (the API adds `fo=json` to any
//!   loc.gov listing). The generic `/search/` path is not used: loc.gov's
//!   robots.txt disallows it.
//! - Documentation: <https://www.loc.gov/apis/json-and-yaml/>
//!   (requests, parameters and responses are on its sub-pages; no key is
//!   needed and the page warns that requests above the allowed rate are blocked).
//!
//! Parameters used: `q`, `c` (count), `sp` (page), `fa=online-format:image`
//! (digitized items), `dates=from/to` and `fa=language:<name>`. The
//! manifest URL is `<item URL>manifest.json`, the address an item's own JSON
//! gives as `iiif_manifest_url`. loc.gov's robots.txt asks for a
//! `Crawl-delay`, which [`Http`] honours.
use super::{first_str, url_with, year_range};
use crate::{Hit, Http, Query, Source, SourceError};
use serde_json::Value;

pub const ID: &str = "loc";
const NAME: &str = "Library of Congress";

pub struct Loc {
    base: String,
}

impl Loc {
    pub fn new() -> Loc {
        Loc::with_base("https://www.loc.gov")
    }

    pub fn with_base(base: impl Into<String>) -> Loc {
        Loc { base: base.into() }
    }
}

impl Default for Loc {
    fn default() -> Self {
        Loc::new()
    }
}

fn absolute(url: &str) -> String {
    match url.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    }
}

/// Hits in an answer of the JSON API; items that are not digitized item records are skipped.
pub fn parse(v: &Value) -> Result<Vec<Hit>, SourceError> {
    let results = v["results"].as_array().ok_or_else(|| SourceError::Parse("no `results` array".into()))?;
    let mut hits = Vec::new();
    for r in results {
        let Some(url) = r["url"].as_str().map(absolute) else { continue };
        if r["digitized"] != true || !url.contains("/item/") {
            continue;
        }
        let shelfmark = first_str(&r["shelf_id"]).filter(|s| !s.starts_with("http") && !s.starts_with('['));
        hits.push(Hit {
            source: ID.into(),
            title: r["title"].as_str().unwrap_or("(untitled)").to_string(),
            institution: Some(NAME.into()),
            shelfmark,
            date: first_str(&r["date"]),
            // Rights differ per item and sit on the item record, not in search results.
            licence: first_str(&r["rights"]),
            thumbnail: first_str(&r["image_url"]).map(|u| absolute(&u)),
            manifest_url: format!("{}manifest.json", if url.ends_with('/') { url.clone() } else { format!("{url}/") }),
            landing_url: Some(url),
        });
    }
    Ok(hits)
}

#[async_trait::async_trait]
impl Source for Loc {
    fn id(&self) -> &str {
        ID
    }
    fn name(&self) -> &str {
        NAME
    }
    async fn search(&self, q: &Query, http: &Http) -> Result<Vec<Hit>, SourceError> {
        let (page, per_page) = q.bounded();
        let mut params = vec![
            ("fo", "json".to_string()),
            ("q", q.text.clone()),
            ("c", per_page.to_string()),
            ("sp", page.to_string()),
            ("fa", "online-format:image".into()),
        ];
        if let Some((from, to)) = year_range(q) {
            params.push(("dates", format!("{from}/{to}")));
        }
        if let Some(l) = &q.filters.language {
            // `fa` repeats: one facet per value.
            params.push(("fa", format!("language:{}", l.to_lowercase())));
        }
        let url = url_with(&format!("{}/manuscripts/", self.base), &params)?;
        parse(&http.get_json(&url).await?)
    }
}

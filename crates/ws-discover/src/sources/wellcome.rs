//! Wellcome Collection, through its catalogue API.
//!
//! - Endpoint: `GET https://api.wellcomecollection.org/catalogue/v2/works`
//! - Documentation: <https://developers.wellcomecollection.org/api/catalogue>
//!   (IIIF side: <https://developers.wellcomecollection.org/docs/iiif>)
//!
//! Parameters used: `query`, `page`, `pageSize` (at most 100), `include`,
//! `items.locations.locationType=iiif-presentation` (only works that have a
//! manifest), `production.dates.from` / `.to` and `languages` (ISO 639-2).
//! The manifest is the work's `iiif-presentation` item location. The API is
//! open and needs no key.
use super::{first_str, url_with};
use crate::{Hit, Http, Query, Source, SourceError};
use serde_json::Value;

pub const ID: &str = "wellcome";
const NAME: &str = "Wellcome Collection";

pub struct Wellcome {
    base: String,
}

impl Wellcome {
    pub fn new() -> Wellcome {
        Wellcome::with_base("https://api.wellcomecollection.org")
    }

    pub fn with_base(base: impl Into<String>) -> Wellcome {
        Wellcome { base: base.into() }
    }
}

impl Default for Wellcome {
    fn default() -> Self {
        Wellcome::new()
    }
}

/// Hits in an answer of the works endpoint; works without a manifest are skipped.
pub fn parse(v: &Value) -> Result<Vec<Hit>, SourceError> {
    let results = v["results"].as_array().ok_or_else(|| SourceError::Parse("no `results` array".into()))?;
    let mut hits = Vec::new();
    for w in results {
        let Some(manifest_url) = w["items"]
            .as_array()
            .into_iter()
            .flatten()
            .flat_map(|i| i["locations"].as_array().into_iter().flatten())
            .find(|l| l["locationType"]["id"] == "iiif-presentation")
            .and_then(|l| l["url"].as_str())
        else {
            continue;
        };
        let id_of = |kind: &str| {
            w["identifiers"].as_array().into_iter().flatten().find(|i| i["identifierType"]["id"] == kind).and_then(|i| i["value"].as_str())
        };
        let licence = &w["thumbnail"]["license"];
        hits.push(Hit {
            source: ID.into(),
            title: w["title"].as_str().unwrap_or("(untitled)").to_string(),
            institution: Some(NAME.into()),
            shelfmark: id_of("calm-ref-no").or_else(|| id_of("sierra-system-number")).map(str::to_string),
            date: w["production"].as_array().into_iter().flatten().flat_map(|p| p["dates"].as_array().into_iter().flatten()).find_map(|d| first_str(&d["label"])),
            licence: first_str(&licence["label"]).or_else(|| first_str(&licence["id"])),
            thumbnail: first_str(&w["thumbnail"]["url"]),
            manifest_url: manifest_url.to_string(),
            landing_url: w["id"].as_str().map(|id| format!("https://wellcomecollection.org/works/{id}")),
        });
    }
    Ok(hits)
}

#[async_trait::async_trait]
impl Source for Wellcome {
    fn id(&self) -> &str {
        ID
    }
    fn name(&self) -> &str {
        NAME
    }
    async fn search(&self, q: &Query, http: &Http) -> Result<Vec<Hit>, SourceError> {
        let (page, per_page) = q.bounded();
        let mut params = vec![
            ("query", q.text.clone()),
            ("page", page.to_string()),
            ("pageSize", per_page.to_string()),
            ("include", "items,production,identifiers".into()),
            ("items.locations.locationType", "iiif-presentation".into()),
        ];
        if let Some(y) = q.filters.date_from {
            params.push(("production.dates.from", format!("{y:04}-01-01")));
        }
        if let Some(y) = q.filters.date_to {
            params.push(("production.dates.to", format!("{y:04}-12-31")));
        }
        if let Some(l) = &q.filters.language {
            params.push(("languages", l.clone()));
        }
        let url = url_with(&format!("{}/catalogue/v2/works", self.base), &params)?;
        parse(&http.get_json(&url).await?)
    }
}

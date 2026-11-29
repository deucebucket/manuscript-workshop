//! Europeana, through its Search API.
//!
//! - Endpoint: `GET https://api.europeana.eu/record/v2/search.json`
//! - Documentation: <https://pro.europeana.eu/page/search>; manifests:
//!   <https://pro.europeana.eu/page/iiif> (`https://iiif.europeana.eu/presentation/<dataset>/<record>/manifest`).
//!
//! The API needs a key (`wskey`). Europeana's pages use the shared key
//! `api2demo` only in their examples and ask everyone to register their own
//! free key for real use, so there is no default: without
//! `europeana_key` in `[discover]` this source answers
//! [`SourceError::NotConfigured`]. Parameters used: `query`, `rows`,
//! `start` (1-based), `media=true`, `qf=YEAR:[a TO b]` and `qf=LANGUAGE:<code>`.
//! The key never appears in an error message.
use super::{first_str, url_with};
use crate::{Hit, Http, Query, Source, SourceError};
use serde_json::Value;

pub const ID: &str = "europeana";
const NAME: &str = "Europeana";

pub struct Europeana {
    base: String,
    key: Option<String>,
}

impl Europeana {
    pub fn new(key: Option<String>) -> Europeana {
        Europeana::with_base("https://api.europeana.eu", key)
    }

    pub fn with_base(base: impl Into<String>, key: Option<String>) -> Europeana {
        Europeana { base: base.into(), key: key.filter(|k| !k.trim().is_empty()) }
    }
}

/// Hits in an answer of the Search API.
pub fn parse(v: &Value) -> Result<Vec<Hit>, SourceError> {
    if v["success"] == false {
        return Err(SourceError::Request(format!("Europeana refused the request: {}", v["error"].as_str().unwrap_or("no reason given"))));
    }
    let items = v["items"].as_array().ok_or_else(|| SourceError::Parse("no `items` array".into()))?;
    let mut hits = Vec::new();
    for it in items {
        let Some(id) = it["id"].as_str().filter(|id| id.starts_with('/')) else { continue };
        hits.push(Hit {
            source: ID.into(),
            title: first_str(&it["title"]).unwrap_or_else(|| "(untitled)".into()),
            institution: first_str(&it["dataProvider"]),
            shelfmark: None,
            date: first_str(&it["year"]),
            licence: first_str(&it["rights"]),
            thumbnail: first_str(&it["edmPreview"]),
            manifest_url: format!("https://iiif.europeana.eu/presentation{id}/manifest"),
            landing_url: first_str(&it["edmIsShownAt"]).or_else(|| first_str(&it["guid"])),
        });
    }
    Ok(hits)
}

#[async_trait::async_trait]
impl Source for Europeana {
    fn id(&self) -> &str {
        ID
    }
    fn name(&self) -> &str {
        NAME
    }
    async fn search(&self, q: &Query, http: &Http) -> Result<Vec<Hit>, SourceError> {
        let key = self
            .key
            .as_ref()
            .ok_or_else(|| SourceError::NotConfigured("Europeana needs your own free API key: set europeana_key in [discover]".into()))?;
        let (page, per_page) = q.bounded();
        let mut params = vec![
            ("wskey", key.clone()),
            ("query", q.text.clone()),
            ("rows", per_page.to_string()),
            ("start", ((page - 1) * per_page + 1).to_string()),
            ("media", "true".into()),
        ];
        if q.filters.date_from.is_some() || q.filters.date_to.is_some() {
            let f = |y: Option<i32>| y.map_or("*".to_string(), |y| y.to_string());
            params.push(("qf", format!("YEAR:[{} TO {}]", f(q.filters.date_from), f(q.filters.date_to))));
        }
        if let Some(l) = &q.filters.language {
            params.push(("qf", format!("LANGUAGE:{l}")));
        }
        let url = url_with(&format!("{}/record/v2/search.json", self.base), &params)?;
        parse(&http.get_json(&url).await?)
    }
}

//! One adapter per source, each on that source's official API.
//!
//! Left out because no official search API exists for them (see the report
//! of the change that added this crate): Biblissima's IIIF Collections app
//! and portal, e-codices, OPenn, and Harvard's LibraryCloud (its records do
//! not carry an IIIF manifest URL).
use crate::{DiscoverConfig, Query, Source};
use reqwest::Url;

pub mod digital_scriptorium;
pub mod europeana;
pub mod loc;
pub mod wellcome;

/// Every id [`build`] knows.
pub const ALL: [&str; 4] = ["wellcome", "loc", "digital-scriptorium", "europeana"];

/// The adapters for the ids in `cfg.enabled`, and the ids that name none.
pub fn build(cfg: &DiscoverConfig) -> (Vec<Box<dyn Source>>, Vec<String>) {
    let mut sources: Vec<Box<dyn Source>> = Vec::new();
    let mut unknown = Vec::new();
    for id in &cfg.enabled {
        if sources.iter().any(|s| s.id() == id) {
            continue;
        }
        match id.as_str() {
            "wellcome" => sources.push(Box::new(wellcome::Wellcome::new())),
            "loc" => sources.push(Box::new(loc::Loc::new())),
            "digital-scriptorium" => sources.push(Box::new(digital_scriptorium::DigitalScriptorium::new())),
            "europeana" => sources.push(Box::new(europeana::Europeana::new(cfg.europeana_key.clone()))),
            other => unknown.push(other.to_string()),
        }
    }
    (sources, unknown)
}

/// `base` with `params` as its query string, percent-encoded.
pub(crate) fn url_with(base: &str, params: &[(&str, String)]) -> Result<String, crate::SourceError> {
    Url::parse_with_params(base, params.iter().map(|(k, v)| (*k, v.as_str())))
        .map(|u| u.to_string())
        .map_err(|e| crate::SourceError::Request(format!("bad URL: {e}")))
}

/// First string of a JSON value that is a string or an array of them.
pub(crate) fn first_str(v: &serde_json::Value) -> Option<String> {
    let s = match v {
        serde_json::Value::String(s) => Some(s.as_str()),
        serde_json::Value::Array(a) => a.iter().find_map(|x| x.as_str()),
        _ => None,
    }?;
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

pub(crate) fn year_range(q: &Query) -> Option<(i32, i32)> {
    match (q.filters.date_from, q.filters.date_to) {
        (None, None) => None,
        (from, to) => Some((from.unwrap_or(0), to.unwrap_or(2100))),
    }
}

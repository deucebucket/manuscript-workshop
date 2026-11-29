//! The types shared by every source.
use crate::Http;
use serde::{Deserialize, Serialize};

/// Optional narrowing of a search. A source that cannot apply a filter
/// ignores it (each adapter's module doc says which it applies).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filters {
    /// Earliest year of production.
    pub date_from: Option<i32>,
    /// Latest year of production.
    pub date_to: Option<i32>,
    /// Language, as a name or code the source understands (for example `latin` or `lat`).
    pub language: Option<String>,
}

/// What to look for. `page` starts at 1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub text: String,
    pub page: u32,
    pub per_page: u32,
    pub filters: Filters,
}

impl Query {
    pub fn new(text: impl Into<String>) -> Query {
        Query { text: text.into(), page: 1, per_page: 20, filters: Filters::default() }
    }

    /// `per_page` kept within what the sources accept, `page` at least 1.
    pub fn bounded(&self) -> (u32, u32) {
        (self.page.max(1), self.per_page.clamp(1, 100))
    }
}

/// One manuscript found at a source. Every hit has a manifest URL, which is
/// what the importer takes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    /// Id of the source that returned it.
    pub source: String,
    pub title: String,
    pub institution: Option<String>,
    pub shelfmark: Option<String>,
    pub date: Option<String>,
    /// Licence or rights statement of the images, as the source gives it.
    pub licence: Option<String>,
    pub thumbnail: Option<String>,
    pub manifest_url: String,
    pub landing_url: Option<String>,
}

/// Why a source gave no hits.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// The source refused or cannot serve us (403, 429, 503, challenge or
    /// captcha page, robots.txt unreachable). Final: it is not retried.
    #[error("source unavailable: {0}")]
    Unavailable(String),
    /// The host's robots.txt disallows this request.
    #[error("disallowed by robots.txt: {0}")]
    RobotsDisallowed(String),
    /// The network policy refused the destination.
    #[error("network policy: {0}")]
    Blocked(String),
    /// The source needs configuration that is missing (for example a key).
    #[error("not configured: {0}")]
    NotConfigured(String),
    /// The request failed (network error, timeout, unexpected status).
    #[error("request failed: {0}")]
    Request(String),
    /// The answer was not what the documented API describes.
    #[error("unexpected response: {0}")]
    Parse(String),
}

impl SourceError {
    /// A stable short name for the kind of failure.
    pub fn kind(&self) -> &'static str {
        match self {
            SourceError::Unavailable(_) => "unavailable",
            SourceError::RobotsDisallowed(_) => "robots",
            SourceError::Blocked(_) => "blocked",
            SourceError::NotConfigured(_) => "not_configured",
            SourceError::Request(_) => "request",
            SourceError::Parse(_) => "parse",
        }
    }
}

impl Serialize for SourceError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("SourceError", 2)?;
        st.serialize_field("kind", self.kind())?;
        st.serialize_field("message", &self.to_string())?;
        st.end()
    }
}

/// One aggregator, reached through its official API.
#[async_trait::async_trait]
pub trait Source: Send + Sync {
    /// Short stable id used in config and on the command line.
    fn id(&self) -> &str;
    /// Display name.
    fn name(&self) -> &str;
    async fn search(&self, q: &Query, http: &Http) -> Result<Vec<Hit>, SourceError>;
}

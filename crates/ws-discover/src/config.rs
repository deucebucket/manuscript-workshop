//! The `[discover]` section of the workshop config.
use serde::Deserialize;

/// Ids enabled when the config does not say.
pub const DEFAULT_ENABLED: [&str; 3] = ["wellcome", "loc", "digital-scriptorium"];

/// `[discover]`: every field is optional.
///
/// ```toml
/// [discover]
/// enabled = ["wellcome", "loc", "digital-scriptorium", "europeana"]
/// europeana_key = "your-own-key"   # free, from Europeana; required for "europeana"
/// min_interval_ms = 1000           # per host
/// ```
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DiscoverConfig {
    /// Source ids to search.
    pub enabled: Vec<String>,
    /// The user's own Europeana API key.
    pub europeana_key: Option<String>,
    /// Minimum time between two requests to one host.
    pub min_interval_ms: u64,
    /// Most requests in flight at once, over all hosts.
    pub max_concurrency: usize,
    /// Give up on one request after this long.
    pub request_timeout_secs: u64,
}

impl Default for DiscoverConfig {
    fn default() -> Self {
        DiscoverConfig {
            enabled: DEFAULT_ENABLED.iter().map(|s| s.to_string()).collect(),
            europeana_key: None,
            min_interval_ms: 1000,
            max_concurrency: 4,
            request_timeout_secs: 30,
        }
    }
}

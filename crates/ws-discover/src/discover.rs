//! Querying every enabled source at once.
use crate::sources;
use crate::{DiscoverConfig, Hit, Http, Query, Source, SourceError};
use futures_util::future::join_all;
use serde::Serialize;
use std::collections::HashSet;
use ws_library::net_policy::NetPolicy;

/// What one source answered: its hits, or why it gave none.
#[derive(Debug, Clone, Serialize)]
pub struct SourceResult {
    pub source: String,
    pub name: String,
    pub hits: Vec<Hit>,
    pub error: Option<SourceError>,
}

/// The enabled sources and the polite client they share.
pub struct Discover {
    sources: Vec<Box<dyn Source>>,
    http: Result<Http, String>,
    unknown: Vec<String>,
    policy: NetPolicy,
}

impl Discover {
    /// The sources named in `cfg.enabled`, reached with the public-hosts-only policy.
    pub fn new(cfg: &DiscoverConfig) -> Discover {
        Discover::with_policy(cfg, NetPolicy::default())
    }

    pub fn with_policy(cfg: &DiscoverConfig, policy: NetPolicy) -> Discover {
        let (sources, unknown) = sources::build(cfg);
        Discover::with_sources(cfg, policy, sources, unknown)
    }

    /// Search exactly `sources` (for adapters pointed at another base URL).
    pub fn with_sources(cfg: &DiscoverConfig, policy: NetPolicy, sources: Vec<Box<dyn Source>>, unknown: Vec<String>) -> Discover {
        let http = Http::with_policy(cfg, policy).map_err(|e| e.without_url().to_string());
        Discover { sources, http, unknown, policy }
    }

    /// Ids of the sources that will be searched, in order.
    pub fn source_ids(&self) -> Vec<&str> {
        self.sources.iter().map(|s| s.id()).collect()
    }

    /// Ids in the config that name no known source.
    pub fn unknown_sources(&self) -> &[String] {
        &self.unknown
    }

    /// Ask every source concurrently. One result per source, in source
    /// order; a source that fails is a result with an error, never a
    /// failure of the whole search. Hits already returned by an earlier
    /// source (same manifest URL) are dropped from later ones.
    pub async fn search_all(&self, q: &Query) -> Vec<SourceResult> {
        self.search_only(q, None).await
    }

    /// Like [`search_all`](Self::search_all), but asks only the source whose
    /// id is `only` (every source when `None`). An id that names no enabled
    /// source gives no results.
    pub async fn search_only(&self, q: &Query, only: Option<&str>) -> Vec<SourceResult> {
        let chosen: Vec<&dyn Source> = self.sources.iter().map(|s| s.as_ref()).filter(|s| only.is_none_or(|id| s.id() == id)).collect();
        let http = match &self.http {
            Ok(h) => h,
            Err(why) => {
                let err = SourceError::Request(format!("HTTP client: {why}"));
                return chosen.iter().map(|s| result(*s, Err(err.clone()))).collect();
            }
        };
        let answers = join_all(chosen.iter().map(|s| s.search(q, http))).await;
        let mut results: Vec<SourceResult> = chosen.iter().zip(answers).map(|(s, a)| result(*s, a)).collect();
        sanitize(&mut results, &self.policy);
        dedupe(&mut results);
        results
    }
}

fn result(s: &dyn Source, answer: Result<Vec<Hit>, SourceError>) -> SourceResult {
    let (hits, error) = match answer {
        Ok(hits) => (hits, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    SourceResult { source: s.id().to_string(), name: s.name().to_string(), hits, error }
}

/// What a source's answer may carry: its URLs come from outside, so a hit whose manifest URL is
/// not an absolute public http(s) address is dropped (never a local path, `file:`, `data:` or a
/// private or loopback address), and a thumbnail or landing URL that is not one is removed.
/// When hits are dropped the result says how many, as its `error`, unless it already has one.
pub fn sanitize(results: &mut [SourceResult], policy: &NetPolicy) {
    let good = |u: &str| ws_library::net_policy::remote_http_url(u).is_some_and(|t| policy.check_url(&t).is_ok());
    for r in results.iter_mut() {
        let before = r.hits.len();
        r.hits.retain(|h| good(&h.manifest_url));
        for h in r.hits.iter_mut() {
            h.thumbnail = h.thumbnail.take().filter(|u| good(u));
            h.landing_url = h.landing_url.take().filter(|u| good(u));
        }
        let dropped = before - r.hits.len();
        if dropped > 0 && r.error.is_none() {
            r.error = Some(SourceError::Parse(format!("{dropped} result(s) left out: their manifest address was not a public http(s) URL")));
        }
    }
}

fn manifest_key(url: &str) -> String {
    url.trim().trim_end_matches('/').to_string()
}

/// Remove hits whose manifest URL was already seen, in this or an earlier
/// result. The first hit stays; fields it lacks are filled in from the duplicate.
pub fn dedupe(results: &mut [SourceResult]) {
    let mut seen: HashSet<String> = HashSet::new();
    let mut extra: Vec<Hit> = Vec::new(); // duplicates, to fill gaps in the kept hit
    for r in results.iter_mut() {
        r.hits.retain(|h| {
            if seen.insert(manifest_key(&h.manifest_url)) {
                true
            } else {
                extra.push(h.clone());
                false
            }
        });
    }
    for dup in extra {
        let key = manifest_key(&dup.manifest_url);
        let kept = results.iter_mut().flat_map(|r| r.hits.iter_mut()).find(|h| manifest_key(&h.manifest_url) == key);
        if let Some(h) = kept {
            h.institution = h.institution.take().or(dup.institution);
            h.shelfmark = h.shelfmark.take().or(dup.shelfmark);
            h.date = h.date.take().or(dup.date);
            h.licence = h.licence.take().or(dup.licence);
            h.thumbnail = h.thumbnail.take().or(dup.thumbnail);
            h.landing_url = h.landing_url.take().or(dup.landing_url);
        }
    }
}

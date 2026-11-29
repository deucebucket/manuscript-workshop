//! The polite client every source request goes through.
use crate::challenge::challenge_marker;
use crate::robots::Robots;
use crate::{DiscoverConfig, SourceError};
use reqwest::header::{ACCEPT, RETRY_AFTER, USER_AGENT as UA_HEADER};
use reqwest::{StatusCode, Url};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{OnceCell, Semaphore};
use ws_library::net_policy::{blocked_reason, NetPolicy};

/// Generic, with no personal contact data.
pub const USER_AGENT: &str = concat!("manuscript-workshop/", env!("CARGO_PKG_VERSION"));
/// The product token robots.txt groups are matched against.
const AGENT_TOKEN: &str = "manuscript-workshop";
/// No answer is read past this many bytes.
const MAX_BODY: usize = 8 * 1024 * 1024;

type RobotsCell = Arc<OnceCell<Arc<Robots>>>;

/// GET requests with robots.txt, a per-host interval, a global concurrency
/// cap and challenge detection. There are no retries: whatever a host
/// answers is final for this request.
pub struct Http {
    client: reqwest::Client,
    policy: NetPolicy,
    min_interval: Duration,
    timeout: Duration,
    gate: Semaphore,
    robots: Mutex<HashMap<String, RobotsCell>>,
    next_slot: Mutex<HashMap<String, Instant>>,
}

fn host_key(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(h), Some(p)) => format!("{h}:{p}"),
        (Some(h), None) => h.to_string(),
        _ => String::new(),
    }
}

fn req_error(err: reqwest::Error) -> SourceError {
    if let Some(why) = blocked_reason(&err) {
        return SourceError::Blocked(why);
    }
    if err.is_timeout() {
        return SourceError::Request("timed out".into());
    }
    SourceError::Request(err.without_url().to_string())
}

impl Http {
    /// The public-hosts-only network policy.
    pub fn new(cfg: &DiscoverConfig) -> Result<Http, reqwest::Error> {
        Http::with_policy(cfg, NetPolicy::default())
    }

    pub fn with_policy(cfg: &DiscoverConfig, policy: NetPolicy) -> Result<Http, reqwest::Error> {
        Ok(Http {
            client: policy.client()?,
            policy,
            min_interval: Duration::from_millis(cfg.min_interval_ms),
            timeout: Duration::from_secs(cfg.request_timeout_secs.max(1)),
            gate: Semaphore::new(cfg.max_concurrency.max(1)),
            robots: Mutex::new(HashMap::new()),
            next_slot: Mutex::new(HashMap::new()),
        })
    }

    /// GET `url` and parse the answer as JSON.
    pub async fn get_json(&self, url: &str) -> Result<Value, SourceError> {
        self.get_json_as(url, "application/json").await
    }

    /// Like [`get_json`](Self::get_json) with another `Accept` header.
    pub async fn get_json_as(&self, url: &str, accept: &str) -> Result<Value, SourceError> {
        let body = self.get_text(url, accept).await?;
        serde_json::from_str(&body).map_err(|e| SourceError::Parse(format!("not JSON: {e}")))
    }

    /// GET `url` and return the body of a 2xx answer.
    pub async fn get_text(&self, url: &str, accept: &str) -> Result<String, SourceError> {
        self.policy.check_url(url).map_err(|b| SourceError::Blocked(b.to_string()))?;
        let url = Url::parse(url).map_err(|e| SourceError::Request(format!("not a URL: {e}")))?;
        let robots = self.robots_for(&url).await?;
        let target = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        };
        if !robots.allows(&target) {
            return Err(SourceError::RobotsDisallowed(format!("{}{}", host_key(&url), url.path())));
        }
        let interval = self.min_interval.max(robots.crawl_delay().unwrap_or_default());
        let (status, body) = self.fetch(&url, interval, accept).await?;
        if status.is_success() {
            Ok(body)
        } else {
            Err(SourceError::Request(format!("HTTP {} from {}{}", status.as_u16(), host_key(&url), url.path())))
        }
    }

    /// Cached after the first request to the host.
    async fn robots_for(&self, url: &Url) -> Result<Arc<Robots>, SourceError> {
        let host = host_key(url);
        let cell = self.robots.lock().unwrap().entry(host).or_default().clone();
        let robots = cell
            .get_or_try_init(|| async {
                let mut robots_url = url.clone();
                robots_url.set_path("/robots.txt");
                robots_url.set_query(None);
                let (status, body) = self.fetch(&robots_url, self.min_interval, "text/plain").await?;
                Ok::<_, SourceError>(Arc::new(match status {
                    s if s.is_success() => Robots::parse(&body, AGENT_TOKEN),
                    // No robots.txt: nothing is disallowed.
                    StatusCode::NOT_FOUND | StatusCode::GONE => Robots::allow_all(),
                    s if s.is_client_error() => Robots::allow_all(),
                    s => return Err(SourceError::Unavailable(format!("robots.txt of {} unreachable (HTTP {})", host_key(url), s.as_u16()))),
                }))
            })
            .await?;
        Ok(robots.clone())
    }

    /// Wait for this host's next free slot, then make one request. Challenge
    /// pages, 401, 403, 429 and 503 become [`SourceError::Unavailable`]; any
    /// other status is returned for the caller to judge.
    async fn fetch(&self, url: &Url, interval: Duration, accept: &str) -> Result<(StatusCode, String), SourceError> {
        self.wait_slot(&host_key(url), interval).await;
        let _permit = self.gate.acquire().await.map_err(|_| SourceError::Request("client closed".into()))?;
        let mut resp = self
            .client
            .get(url.clone())
            .header(UA_HEADER, USER_AGENT)
            .header(ACCEPT, accept)
            .timeout(self.timeout)
            .send()
            .await
            .map_err(req_error)?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let mut bytes: Vec<u8> = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(req_error)? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_BODY {
                return Err(SourceError::Request("answer too large".into()));
            }
        }
        let body = String::from_utf8_lossy(&bytes).into_owned();
        let place = format!("{}{}", host_key(url), url.path());
        if let Some(marker) = challenge_marker(&headers, &body) {
            return Err(SourceError::Unavailable(format!("{place} answered with a challenge or captcha page (HTTP {}, {marker})", status.as_u16())));
        }
        let unavailable = match status {
            StatusCode::TOO_MANY_REQUESTS => {
                let wait = headers.get(RETRY_AFTER).and_then(|v| v.to_str().ok()).map(|v| format!(", Retry-After {v}")).unwrap_or_default();
                Some(format!("rate limited by {place} (HTTP 429{wait})"))
            }
            StatusCode::FORBIDDEN => Some(format!("access denied by {place} (HTTP 403)")),
            StatusCode::UNAUTHORIZED => Some(format!("{place} requires authentication (HTTP 401)")),
            StatusCode::SERVICE_UNAVAILABLE => Some(format!("{place} is unavailable (HTTP 503)")),
            _ => None,
        };
        match unavailable {
            Some(reason) => Err(SourceError::Unavailable(reason)),
            None => Ok((status, body)),
        }
    }

    /// Reserve the next slot of `host` (at least `interval` after the last
    /// one reserved) and sleep until it comes.
    async fn wait_slot(&self, host: &str, interval: Duration) {
        let slot = {
            let mut slots = self.next_slot.lock().unwrap();
            let now = Instant::now();
            let slot = slots.get(host).map_or(now, |next| (*next).max(now));
            slots.insert(host.to_string(), slot + interval);
            slot
        };
        tokio::time::sleep_until(tokio::time::Instant::from_std(slot)).await;
    }
}

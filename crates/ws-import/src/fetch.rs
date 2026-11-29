//! Blocking, size-limited fetches through the network policy.
use crate::error::{ImportError, Result};
use std::future::Future;
use std::time::Duration;
use ws_library::mirror::{get, with_retry, Failure, Http, RetryPolicy};
use ws_library::net_policy::NetPolicy;

/// Sent on every request. Generic: no contact data leaves the machine.
pub const USER_AGENT: &str = concat!("manuscript-workshop/", env!("CARGO_PKG_VERSION"));

pub struct Fetched {
    pub bytes: Vec<u8>,
    pub content_type: String,
    /// The URL after redirects.
    pub url: String,
    /// The body was longer than the limit and was cut (only when truncation was asked for).
    pub truncated: bool,
}

/// Run `fut` to completion on a private runtime and thread, so this works
/// from sync code and from inside an async runtime's worker alike.
pub(crate) fn block_on<F>(fut: F) -> F::Output
where
    F: Future + Send,
    F::Output: Send,
{
    std::thread::scope(|s| {
        s.spawn(|| {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio runtime");
            rt.block_on(fut)
        })
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
    })
}

#[derive(Clone, Copy)]
pub struct Fetcher {
    pub net: NetPolicy,
    pub retry: RetryPolicy,
    pub timeout: Duration,
}

impl Fetcher {
    pub fn new(net: NetPolicy, retry: Option<RetryPolicy>) -> Fetcher {
        Fetcher {
            net,
            retry: retry.unwrap_or(RetryPolicy { retries: 2, base_delay: Duration::from_millis(500) }),
            timeout: Duration::from_secs(20),
        }
    }

    /// GET `url`. A body over `max_bytes` is an error, or is cut when `truncate`.
    pub fn get(&self, url: &str, max_bytes: u64, truncate: bool) -> Result<Fetched> {
        let fail = |msg: String| ImportError::Fetch { url: url.to_string(), msg };
        let this = *self;
        let url_owned = url.to_string();
        block_on(async move {
            let http = Http::new(this.net)?;
            with_retry(this.retry, || one(&http, &url_owned, max_bytes, truncate, this.timeout)).await
        })
        .map_err(fail)
    }
}

async fn one(
    http: &Http,
    url: &str,
    max: u64,
    truncate: bool,
    timeout: Duration,
) -> std::result::Result<Fetched, Failure> {
    let work = async {
        let mut resp = get(http, url).await?;
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let final_url = resp.url().to_string();
        let mut bytes = Vec::new();
        let mut truncated = false;
        while let Some(chunk) = resp.chunk().await.map_err(|e| Failure::Transient(e.to_string()))? {
            let room = (max as usize).saturating_sub(bytes.len());
            if chunk.len() > room {
                if !truncate {
                    return Err(Failure::Permanent(format!("larger than {max} bytes")));
                }
                bytes.extend_from_slice(&chunk[..room]);
                truncated = true;
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(Fetched { bytes, content_type, url: final_url, truncated })
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(r) => r,
        Err(_) => Err(Failure::Transient(format!("timed out after {}s", timeout.as_secs()))),
    }
}

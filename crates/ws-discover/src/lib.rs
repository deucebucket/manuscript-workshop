//! Search for manuscripts across open IIIF aggregators.
//!
//! Every source is reached through its official, documented API only (see
//! each module in [`sources`]); nothing here scrapes an HTML search page.
//! All requests go through [`Http`], the polite client:
//!
//! - the network policy of `ws-library` (no private addresses, controlled
//!   redirects);
//! - `robots.txt` fetched once per host, cached, and honoured (the group for
//!   our agent, else `*`; `Crawl-delay` is respected; a missing file allows);
//! - a minimum interval per host (default one request per second) and a
//!   global cap on requests in flight;
//! - a generic `User-Agent`: `manuscript-workshop/<version>`;
//! - a 403, 429, captcha or challenge page means the source is unavailable
//!   ([`SourceError::Unavailable`]) with the reason. Nothing is retried,
//!   bypassed or spoofed.
//!
//! [`Discover`] queries the enabled sources concurrently; one failing source
//! never fails the whole search.
mod challenge;
mod config;
mod discover;
mod http;
mod model;
pub mod robots;
pub mod sources;

pub use challenge::challenge_marker;
pub use config::DiscoverConfig;
pub use discover::{dedupe, sanitize, Discover, SourceResult};
pub use http::{Http, USER_AGENT};
pub use model::{Filters, Hit, Query, Source, SourceError};

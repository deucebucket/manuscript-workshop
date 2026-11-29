//! Recognising that a host is challenging us (bot check, captcha) rather than answering.
//!
//! A challenge is never solved or worked around: the source is reported
//! unavailable and that is all.
use reqwest::header::HeaderMap;

/// Phrases found in challenge and captcha pages (lower case).
const BODY_MARKERS: [&str; 14] = [
    "captcha",
    "cf-chl",
    "challenge-platform",
    "/cdn-cgi/challenge",
    "just a moment...",
    "attention required! | cloudflare",
    "checking your browser",
    "verify you are human",
    "are you a robot",
    "unusual traffic",
    "ddos protection by",
    "making sure you're not a bot",
    "anubis",
    "access denied",
];

/// What shows that `headers` and `body` are a challenge, if anything does.
/// The body is only searched when it is a web page: an API answers JSON.
pub fn challenge_marker(headers: &HeaderMap, body: &str) -> Option<String> {
    if let Some(v) = headers.get("cf-mitigated").and_then(|v| v.to_str().ok()) {
        return Some(format!("cf-mitigated: {v}"));
    }
    let is_page = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.contains("html"))
        || body.trim_start().starts_with('<');
    if !is_page {
        return None;
    }
    let lower = body.to_ascii_lowercase();
    BODY_MARKERS.iter().find(|m| lower.contains(*m)).map(|m| format!("page mentions {m:?}"))
}

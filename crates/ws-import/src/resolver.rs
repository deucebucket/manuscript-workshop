//! Finding the IIIF manifest of a catalogue or viewer page.
use crate::detect::json_kind;
use crate::error::{ImportError, Result};
use crate::fetch::Fetcher;
use crate::plan::SourceKind;
use crate::robots::Robots;
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;
use ws_library::mirror::RetryPolicy;
use ws_library::net_policy::NetPolicy;

/// Largest page read.
pub const MAX_PAGE_BYTES: u64 = 2 << 20;
/// Candidates fetched to verify them.
const MAX_CANDIDATES: usize = 8;

/// Turns a web page URL into the URL of the IIIF manifest it describes.
/// Another component (aggregator search) can provide its own.
pub trait ManifestResolver: Send + Sync {
    /// `Ok(None)` when the page names no manifest.
    fn find_manifest(&self, page_url: &str) -> Result<Option<String>>;
}

/// The default resolver: reads the page itself (through the network
/// policy, size and time limited, robots.txt honoured) and verifies what it finds.
pub struct HtmlResolver {
    fetcher: Fetcher,
    robots: Robots,
}

impl HtmlResolver {
    pub fn new(net: NetPolicy, retry: Option<RetryPolicy>) -> HtmlResolver {
        HtmlResolver { fetcher: Fetcher::new(net, retry), robots: Robots::new() }
    }
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let pat = format!(r#"(?is)\b{name}\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#);
    let c = Regex::new(&pat).ok()?.captures(tag)?;
    c.get(1).or(c.get(2)).or(c.get(3)).map(|m| unescape(m.as_str()))
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'")
}

fn looks_like_manifest_url(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    let path = l.split(['?', '#']).next().unwrap_or("");
    path.ends_with("manifest.json") || path.ends_with("/manifest") || (path.contains("/iiif/") && path.contains("manifest"))
}

fn push(out: &mut Vec<String>, base: &reqwest::Url, raw: &str) {
    if let Ok(u) = base.join(raw.trim()) {
        // A page can name `file:` or other non-web addresses; only http(s) candidates are kept.
        let Some(s) = ws_library::net_policy::remote_http_url(u.as_str()) else { return };
        if !out.contains(&s) {
            out.push(s);
        }
    }
}

/// Manifest URL candidates from a page's HTML, best first.
pub fn candidates_from_html(base: &reqwest::Url, html: &str) -> Vec<String> {
    static LINK: OnceLock<Regex> = OnceLock::new();
    static SCRIPT: OnceLock<Regex> = OnceLock::new();
    static HREF: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    // <link rel="alternate" type="application/ld+json" | "application/json" href=...>
    for m in re(&LINK, r"(?is)<link\b[^>]*>").find_iter(html) {
        let tag = m.as_str();
        let rel = attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        let ty = attr(tag, "type").unwrap_or_default().to_ascii_lowercase();
        let href = attr(tag, "href").unwrap_or_default();
        let json_type = ty.contains("ld+json") || ty.contains("json");
        if rel.contains("alternate") && json_type && (ty.contains("ld+json") || href.to_ascii_lowercase().contains("iiif")) {
            push(&mut out, base, &href);
        }
    }
    // JSON-LD whose @context is IIIF.
    for m in re(&SCRIPT, r#"(?is)<script\b[^>]*ld\+json[^>]*>(.*?)</script>"#).captures_iter(html) {
        let Ok(v) = serde_json::from_str::<Value>(&m[1]) else { continue };
        if v.get("@context").is_some_and(|c| c.to_string().contains("iiif")) {
            if let Some(id) = v.get("id").or_else(|| v.get("@id")).and_then(Value::as_str) {
                push(&mut out, base, id);
            }
        }
    }
    // Any quoted URL that looks like a manifest.
    for m in re(&HREF, r#"(?is)(?:href|src|data-[a-z-]+|content|value)\s*=\s*(?:"([^"]+)"|'([^']+)')"#).captures_iter(html) {
        let raw = unescape(m.get(1).or(m.get(2)).map_or("", |x| x.as_str()));
        if looks_like_manifest_url(&raw) {
            push(&mut out, base, &raw);
        } else if let Some(inner) = base.join(raw.trim()).ok().and_then(|u| query_manifest(u.as_str())) {
            push(&mut out, base, &inner);
        }
    }
    out
}

/// The `manifest=` or `iiif-content=` parameter of a URL.
fn query_manifest(url: &str) -> Option<String> {
    let u = reqwest::Url::parse(url).ok()?;
    let found = u.query_pairs().find(|(k, _)| k == "manifest" || k == "iiif-content").map(|(_, v)| v.into_owned());
    found.filter(|v| v.starts_with("http://") || v.starts_with("https://"))
}

fn is_iiif_json(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).ok().and_then(|v| json_kind(&v)).is_some()
}

impl HtmlResolver {
    fn verify(&self, url: &str) -> bool {
        let Ok(f) = self.fetcher.get(url, 64 << 20, false) else { return false };
        let Ok(v) = serde_json::from_slice::<Value>(&f.bytes) else { return false };
        match json_kind(&v) {
            Some(SourceKind::IiifManifest) => ws_library::iiif::parse_manifest(&v).is_ok(),
            Some(SourceKind::IiifCollection) => true,
            _ => false,
        }
    }
}

impl ManifestResolver for HtmlResolver {
    fn find_manifest(&self, page_url: &str) -> Result<Option<String>> {
        let base = reqwest::Url::parse(page_url).map_err(|e| ImportError::Unsupported(format!("{page_url}: {e}")))?;
        let mut candidates = Vec::new();
        if let Some(m) = query_manifest(page_url) {
            candidates.push(m);
        }
        if !self.robots.allowed(&self.fetcher, page_url) {
            if candidates.is_empty() {
                return Err(ImportError::RobotsDisallowed(page_url.to_string()));
            }
        } else if candidates.is_empty() || !candidates.iter().any(|c| self.verify(c)) {
            let page = self.fetcher.get(page_url, MAX_PAGE_BYTES, true)?;
            // The URL may itself be an IIIF resource.
            if !page.truncated && page.content_type.contains("json") && is_iiif_json(&page.bytes) {
                return Ok(Some(page_url.to_string()));
            }
            let html = String::from_utf8_lossy(&page.bytes);
            let base = reqwest::Url::parse(&page.url).unwrap_or(base);
            for c in candidates_from_html(&base, &html) {
                if !candidates.contains(&c) {
                    candidates.push(c);
                }
            }
        }
        Ok(candidates.into_iter().take(MAX_CANDIDATES).find(|c| self.verify(c)))
    }
}

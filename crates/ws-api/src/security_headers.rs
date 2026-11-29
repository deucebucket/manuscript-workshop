//! Headers set on every response of both listeners: no framing (click-jacking), no content
//! sniffing, no referrer, and a content security policy that only lets the app run its own
//! scripts. Images may come from `https:` because search results show the libraries' own
//! thumbnails; everything else is same-origin.
use axum::http::{header, HeaderValue};
use axum::response::Response;

/// The policy of the web app (and of every other answer, where it is harmless).
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; \
style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; font-src 'self' data:; \
connect-src 'self'; worker-src 'self'; manifest-src 'self'; media-src 'self' blob:; \
object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

/// Adds the headers unless a handler already chose its own value.
pub async fn add(mut res: Response) -> Response {
    let h = res.headers_mut();
    let set = |h: &mut axum::http::HeaderMap, name: header::HeaderName, value: &'static str| {
        if !h.contains_key(&name) {
            h.insert(name, HeaderValue::from_static(value));
        }
    };
    set(h, header::X_FRAME_OPTIONS, "DENY");
    set(h, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    set(h, header::REFERRER_POLICY, "no-referrer");
    set(h, header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY);
    set(h, header::HeaderName::from_static("cross-origin-opener-policy"), "same-origin");
    res
}

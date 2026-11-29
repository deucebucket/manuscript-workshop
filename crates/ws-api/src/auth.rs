//! Who is calling: one rule per listener, applied to every request.
//!
//! # Trust model
//!
//! **Browser listener.** Two modes, chosen in the config (`local_mode`).
//!
//! - *Local mode* (`local_mode = true`, what `ws init` writes). The caller is
//!   the single local user (`local_user`). Only a request whose `Host` is a
//!   loopback name (`127.0.0.1`, `localhost`, `[::1]`) and that carries no
//!   proxy headers (`Forwarded`, `X-Forwarded-*`, `X-Real-IP`) gets that
//!   identity, so a reverse proxy put in front by mistake does not hand the
//!   local identity to remote visitors. Everyone who can open a connection
//!   to loopback on this machine is trusted: every local account and process
//!   is inside the trust boundary. On a shared machine use proxy mode.
//! - *Proxy mode* (`local_mode = false`). Identity is the request header
//!   named by `proxy_login_header`, looked up in the `allow_logins`
//!   allowlist. A header is only a claim; it is trusted for one reason: the
//!   listener binds loopback, and the only thing meant to connect is an
//!   authenticating reverse proxy that removes any copy of that header the
//!   client sent and sets its own. Consequences:
//!   - Never bind this listener to a non-loopback address (`Config::load`
//!     refuses to), and never expose the proxy without authentication (a
//!     public share that carries no identity header lets nobody in, and one
//!     that passes client headers through lets everybody in).
//!   - Any local process on this machine can connect directly and name any
//!     allowlisted login. Local processes are inside the trust boundary.
//!
//! A browser that is refused gets a short HTML page saying which mode the
//! server is in and how to get in; API clients get `{"error": "unauthorized"}`.
//!
//! **Agent listener.** Identity is `Authorization: Bearer <token>`, checked
//! against the stored token hashes. The proxy login header is never read
//! here: a request with a valid allowlisted login and no token is
//! unauthorized. Agents are local processes, which is precisely who could
//! forge that header.
//!
//! The reverse also holds: the browser listener does not accept tokens.
//!
//! # Web pages on other sites
//!
//! Binding loopback keeps other machines out, but not the web pages open in
//! a browser on this machine (or behind the proxy): a browser will send
//! requests to these listeners on a page's behalf. Two attacks follow, and
//! there is one defence for each, applied before the identity check.
//!
//! **DNS rebinding.** A page on `evil.example` re-points that name at
//! `127.0.0.1` (or at this machine's proxied address). The browser then
//! treats the listener as same-origin with the page, which can read every
//! response. Such a request still carries `Host: evil.example`, so each
//! listener answers only to its own names and refuses the rest with 421:
//! the browser listener to the `browser_hosts` in the config, the agent
//! listener to `127.0.0.1`, `localhost` and `[::1]` (any port). An absolute
//! request target must name an allowed host too.
//!
//! **Cross-site writes.** A page on another site can also just send a
//! POST to the real name; it cannot read the answer, but in local mode, or
//! through the proxy with the visitor's identity header, it would be
//! written under their name. Browsers label such a request with the
//! page's `Origin`. On the browser listener a state-changing request
//! (POST, PATCH, PUT, DELETE) whose `Origin` is not this app's own gets 403
//! `bad_origin`: allowed are `https://<h>` for any `<h>` in `browser_hosts`
//! and `http://<h>` for the loopback ones. A request with no `Origin`
//! (curl, scripts) is allowed, the `Host` check having passed. The agent
//! listener ignores `Origin`: its bearer token is never attached by a
//! browser on its own.
//!
//! Authorship of everything written comes from the [`Identity`] made here,
//! never from a request body.
use crate::error::{blocking, ApiError};
use crate::AppState;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{AUTHORIZATION, HOST, ORIGIN};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method};
use axum::middleware::Next;
use axum::response::Response;
use ws_core::Author;

/// Headers that show a request came through a proxy; local mode never trusts such a request.
const PROXY_HEADERS: [&str; 9] = [
    "forwarded",
    "via",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-forwarded-server",
    "x-forwarded-port",
    "x-real-ip",
    "x-original-forwarded-for",
];

/// Which listener a router serves, and so which credential it accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listener {
    Browser,
    Agent,
}

/// The authenticated caller. Extracting it in a handler fails with 401
/// unless [`authenticate`] ran for the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity(pub Author);

impl<S: Send + Sync> FromRequestParts<S> for Identity {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, ApiError> {
        parts.extensions.get::<Identity>().cloned().ok_or(ApiError::Unauthorized)
    }
}

/// Middleware over a whole router: no route, tile or static file is
/// reachable without the listener's credential, and the `Host` and `Origin`
/// checks come first.
pub(crate) async fn authenticate(
    State((state, listener)): State<(AppState, Listener)>,
    mut req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if !host_allowed(&state, listener, &req) {
        tracing::warn!(?listener, host = ?req.headers().get(HOST), "request for a host that is not allowed");
        return Err(ApiError::HostNotAllowed);
    }
    if listener == Listener::Browser && is_write(req.method()) && !origin_allowed(&state, req.headers()) {
        tracing::warn!(origin = ?req.headers().get(ORIGIN), path = req.uri().path(), "cross-origin write refused");
        return Err(ApiError::BadOrigin);
    }
    let author = match listener {
        Listener::Browser => browser_author(&state, req.headers()),
        Listener::Agent => agent_author(&state, req.headers()).await?,
    };
    let Some(author) = author else {
        tracing::warn!(?listener, path = req.uri().path(), "unauthorized request");
        if listener == Listener::Browser && crate::auth_page::wants_html(&req) {
            return Ok(crate::auth_page::unauthorized(&state.cfg, req.headers()));
        }
        return Err(ApiError::Unauthorized);
    };
    req.extensions_mut().insert(Identity(author));
    req.extensions_mut().insert(listener);
    Ok(next.run(req).await)
}

/// The value of a header that must appear exactly once.
pub(crate) fn single<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

/// `127.0.0.1`, `localhost` or `[::1]`, with or without a port.
pub(crate) fn is_loopback_host(host: &str) -> bool {
    ["127.0.0.1", "localhost", "[::1]"].iter().any(|name| {
        let Some((head, rest)) = host.split_at_checked(name.len()) else {
            return false;
        };
        let port_ok = |p: &str| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok();
        head.eq_ignore_ascii_case(name) && (rest.is_empty() || rest.strip_prefix(':').is_some_and(port_ok))
    })
}

fn is_browser_host(state: &AppState, host: &str) -> bool {
    state.cfg.browser_hosts.iter().any(|allowed| allowed.eq_ignore_ascii_case(host))
}

/// The `Host` header, exactly once, names this listener; so does the
/// request target if it is in absolute form.
fn host_allowed(state: &AppState, listener: Listener, req: &Request) -> bool {
    let allowed = |host: &str| match listener {
        Listener::Browser => is_browser_host(state, host),
        Listener::Agent => is_loopback_host(host),
    };
    single(req.headers(), HOST.as_str()).is_some_and(allowed)
        && req.uri().authority().is_none_or(|authority| allowed(authority.as_str()))
}

fn is_write(method: &Method) -> bool {
    [Method::POST, Method::PATCH, Method::PUT, Method::DELETE].contains(method)
}

/// No `Origin` at all, or the origin of this app: `https://` plus a
/// browser host, or `http://` plus a loopback browser host.
fn origin_allowed(state: &AppState, headers: &HeaderMap) -> bool {
    if !headers.contains_key(ORIGIN) {
        return true;
    }
    let Some(origin) = single(headers, ORIGIN.as_str()).map(str::to_ascii_lowercase) else {
        return false;
    };
    if let Some(host) = origin.strip_prefix("https://") {
        is_browser_host(state, host)
    } else if let Some(host) = origin.strip_prefix("http://") {
        is_browser_host(state, host) && is_loopback_host(host)
    } else {
        false
    }
}

/// Whether a request shows signs of having come through a proxy.
pub(crate) fn is_proxied(headers: &HeaderMap) -> bool {
    PROXY_HEADERS.iter().any(|h| headers.contains_key(*h))
}

fn browser_author(state: &AppState, headers: &HeaderMap) -> Option<Author> {
    if state.cfg.local_mode {
        let loopback = single(headers, HOST.as_str()).is_some_and(is_loopback_host);
        return (loopback && !is_proxied(headers)).then(|| Author::User(state.cfg.local_user.clone()));
    }
    let login = single(headers, state.cfg.login_header())?;
    state.cfg.allow_logins.get(login).cloned().map(Author::User)
}

async fn agent_author(state: &AppState, headers: &HeaderMap) -> Result<Option<Author>, ApiError> {
    let Some(token) = single(headers, AUTHORIZATION.as_str()).and_then(bearer_token) else {
        return Ok(None);
    };
    let (store, token) = (state.store.clone(), token.to_string());
    blocking(move || store.resolve_token(&token)).await
}

fn bearer_token(value: &str) -> Option<&str> {
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}

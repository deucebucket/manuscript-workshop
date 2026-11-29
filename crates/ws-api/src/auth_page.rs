//! Plain HTML pages for a person in a browser: why the workshop refused them (instead of raw
//! JSON) and what to do when the web app is not installed. API clients never get these.
use crate::config::Config;
use axum::extract::Request;
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, HOST};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};

/// A page load in a browser: GET or HEAD whose `Accept` names `text/html`. `fetch()` sends
/// `*/*` by default, so the web app's API calls still get JSON.
pub(crate) fn wants_html(req: &Request) -> bool {
    let html = req
        .headers()
        .get_all(ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| v.split(',').any(|t| t.trim().split(';').next().is_some_and(|m| m.trim().eq_ignore_ascii_case("text/html"))));
    html && (req.method() == Method::GET || req.method() == Method::HEAD)
}

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '&' => "&amp;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn page(status: StatusCode, title: &str, paragraphs: &[String]) -> Response {
    let body: String = paragraphs.iter().map(|p| format!("<p>{p}</p>\n")).collect();
    let html = format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{t}</title><style>body{{font:16px/1.5 system-ui,sans-serif;max-width:40rem;margin:3rem auto;padding:0 1rem;\
         color:#222;background:#fbf8f1}}@media(prefers-color-scheme:dark){{body{{color:#eee;background:#1c1a17}}}}\
         code{{background:rgba(127,127,127,.18);padding:0 .25em;border-radius:3px}}</style></head>\
         <body><h1>{t}</h1>\n{body}</body></html>\n",
        t = escape(title)
    );
    let mut res = (status, html).into_response();
    res.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    res.headers_mut().insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// The 401 page for a browser: which mode the server is in and how to get in. It names config
/// keys, never logins, users or header values.
pub(crate) fn unauthorized(cfg: &Config, headers: &HeaderMap) -> Response {
    let port = cfg.browser_bind.port();
    let local = format!("<code>http://127.0.0.1:{port}/</code> or <code>http://localhost:{port}/</code>");
    let paragraphs = if cfg.local_mode {
        let host = headers.get(HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
        let why = if crate::auth::is_proxied(headers) {
            "This request came through a proxy, and local mode never trusts a proxied request.".to_string()
        } else if !crate::auth::is_loopback_host(host) {
            "This request did not use a loopback address.".to_string()
        } else {
            "This request could not be identified.".to_string()
        };
        vec![
            "This workshop runs in <strong>local mode</strong>: it trusts a browser on the same computer, \
             with no login."
                .to_string(),
            format!("{why} Open {local} on the computer that runs <code>ws serve</code>."),
            "To reach it from other devices, put an authenticating proxy in front and switch the config to \
             proxy mode (<code>local_mode = false</code>, <code>proxy_login_header</code> and \
             <code>[allow_logins]</code>); see the configuration documentation."
                .to_string(),
        ]
    } else {
        vec![
            "This workshop runs in <strong>proxy mode</strong>: it is reached through an authenticating proxy \
             that tells it who you are, and only logins listed in the config's \
             <code>[allow_logins]</code> may use it."
                .to_string(),
            "Open the workshop through the proxy's address, signed in to the proxy. If you are signed in and \
             still see this page, ask the workshop's owner to add your login to <code>[allow_logins]</code>."
                .to_string(),
            format!(
                "Owner on this computer, no proxy? Set <code>local_mode = true</code> in the config (or write a \
                 fresh one with <code>ws init</code>), restart, and open {local}."
            ),
        ]
    };
    page(StatusCode::UNAUTHORIZED, "Sign in to the workshop", &paragraphs)
}

/// `GET /` when no built web app was found: say where it was looked for and how to fix it.
pub(crate) fn web_app_missing(cfg: &Config) -> Response {
    let paragraphs = vec![
        "The workshop is running, but the web app is not installed where it was looked for.".to_string(),
        format!("Looked in: <code>{}</code>", escape(&cfg.web_dist.display().to_string())),
        "Build it with <code>npm ci &amp;&amp; npm run build</code> in the <code>web/</code> folder of the \
         source, or set <code>web_dist</code> in the config to a folder holding its <code>index.html</code>. \
         <code>ws paths</code> shows the folders in use."
            .to_string(),
    ];
    page(StatusCode::NOT_FOUND, "Web app not installed", &paragraphs)
}

//! The polite client against a local server: robots.txt, intervals, challenges, no retries.
mod common;
use common::{quick, serve, Reply, LOCAL};
use std::time::{Duration, Instant};
use ws_discover::{DiscoverConfig, Http, SourceError, USER_AGENT};

fn http(cfg: &DiscoverConfig) -> Http {
    Http::with_policy(cfg, LOCAL).unwrap()
}

#[tokio::test]
async fn robots_disallow_is_respected_and_fetched_once() {
    let robots = "User-agent: *\nDisallow: /private\n";
    let (site, base) = serve(vec![("/robots.txt", Reply::text(robots)), ("/open", Reply::json("{}")), ("/private/x", Reply::json("{}"))]).await;
    let http = http(&quick());
    assert!(http.get_json(&format!("{base}/open")).await.is_ok());
    let err = http.get_json(&format!("{base}/private/x?q=1")).await.unwrap_err();
    assert!(matches!(err, SourceError::RobotsDisallowed(_)), "{err:?}");
    assert!(http.get_json(&format!("{base}/open")).await.is_ok());
    assert_eq!(site.count("/private/x"), 0, "a disallowed URL is never requested");
    assert_eq!(site.count("/robots.txt"), 1, "robots.txt is cached per host");
}

#[tokio::test]
async fn a_group_for_our_agent_is_honoured() {
    let robots = "User-agent: *\nDisallow:\n\nUser-agent: manuscript-workshop\nDisallow: /\n";
    let (site, base) = serve(vec![("/robots.txt", Reply::text(robots)), ("/open", Reply::json("{}"))]).await;
    let err = http(&quick()).get_json(&format!("{base}/open")).await.unwrap_err();
    assert!(matches!(err, SourceError::RobotsDisallowed(_)));
    assert_eq!(site.count("/open"), 0);
}

#[tokio::test]
async fn a_missing_robots_txt_allows() {
    let (site, base) = serve(vec![("/open", Reply::json(r#"{"a":1}"#))]).await; // /robots.txt is a 404
    let v = http(&quick()).get_json(&format!("{base}/open")).await.unwrap();
    assert_eq!(v["a"], 1);
    assert_eq!(site.count("/robots.txt"), 1);
}

#[tokio::test]
async fn an_unreachable_robots_txt_is_unavailable_not_allowed() {
    let (site, base) = serve(vec![("/robots.txt", Reply::status(500)), ("/open", Reply::json("{}"))]).await;
    let err = http(&quick()).get_json(&format!("{base}/open")).await.unwrap_err();
    assert!(matches!(err, SourceError::Unavailable(_)), "{err:?}");
    assert_eq!(site.count("/open"), 0);
}

#[tokio::test]
async fn the_per_host_interval_is_enforced() {
    let (site, base) = serve(vec![("/a", Reply::json("{}"))]).await;
    let cfg = DiscoverConfig { min_interval_ms: 300, ..DiscoverConfig::default() };
    let http = http(&cfg);
    let url = format!("{base}/a");
    // Three requests at once still go out one interval apart.
    let (a, b, c) = tokio::join!(http.get_json(&url), http.get_json(&url), http.get_json(&url));
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    let mut all: Vec<Instant> = site.log.lock().unwrap().iter().map(|l| l.at).collect();
    all.sort();
    assert_eq!(all.len(), 4, "robots.txt and three requests");
    for pair in all.windows(2) {
        assert!(pair[1] - pair[0] >= Duration::from_millis(250), "gap {:?}", pair[1] - pair[0]);
    }
}

#[tokio::test]
async fn crawl_delay_raises_the_interval() {
    let robots = "User-agent: *\nCrawl-delay: 0.6\n";
    let (site, base) = serve(vec![("/robots.txt", Reply::text(robots)), ("/a", Reply::json("{}"))]).await;
    let http = http(&quick());
    let url = format!("{base}/a");
    let (a, b) = tokio::join!(http.get_json(&url), http.get_json(&url));
    assert!(a.is_ok() && b.is_ok());
    let t = site.times("/a");
    let gap = if t[0] > t[1] { t[0] - t[1] } else { t[1] - t[0] };
    assert!(gap >= Duration::from_millis(500), "gap {gap:?}");
}

#[tokio::test]
async fn the_concurrency_cap_is_global() {
    let slow = Reply::json("{}").after(Duration::from_millis(150));
    let (site, base) = serve(vec![("/a", slow.clone()), ("/b", slow)]).await;
    let cfg = DiscoverConfig { max_concurrency: 1, ..quick() };
    let http = http(&cfg);
    let (u1, u2) = (format!("{base}/a"), format!("{base}/b"));
    let (r1, r2, r3) = tokio::join!(http.get_json(&u1), http.get_json(&u2), http.get_json(&u1));
    assert!(r1.is_ok() && r2.is_ok() && r3.is_ok());
    assert_eq!(site.max_in_flight.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_429_is_unavailable_and_not_retried() {
    let (site, base) = serve(vec![("/api", Reply::status(429).with_header("retry-after", "120"))]).await;
    let err = http(&quick()).get_json(&format!("{base}/api")).await.unwrap_err();
    match err {
        SourceError::Unavailable(why) => assert!(why.contains("429") && why.contains("Retry-After 120"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(site.count("/api"), 1, "no retry");
}

#[tokio::test]
async fn a_403_is_unavailable_and_not_retried() {
    let (site, base) = serve(vec![("/api", Reply::status(403))]).await;
    let err = http(&quick()).get_json(&format!("{base}/api")).await.unwrap_err();
    assert!(matches!(&err, SourceError::Unavailable(w) if w.contains("403")), "{err:?}");
    assert_eq!(site.count("/api"), 1);
}

#[tokio::test]
async fn challenge_pages_are_unavailable_whatever_the_status() {
    let cloudflare = "<html><head><title>Just a moment...</title></head><body><div id=\"cf-chl-widget\"></div></body></html>";
    let captcha = "<html><body><form><div class=\"g-recaptcha\"></div></form></body></html>";
    let (site, base) = serve(vec![
        ("/cf503", Reply::html(503, cloudflare)),
        ("/cf200", Reply::html(200, cloudflare)),
        ("/captcha", Reply::html(200, captcha)),
        ("/header", Reply::status(403).with_header("cf-mitigated", "challenge")),
        ("/plain503", Reply::status(503)),
    ])
    .await;
    let http = http(&quick());
    for path in ["/cf503", "/cf200", "/captcha", "/header"] {
        let err = http.get_json(&format!("{base}{path}")).await.unwrap_err();
        assert!(matches!(&err, SourceError::Unavailable(w) if w.contains("challenge")), "{path}: {err:?}");
        assert_eq!(site.count(path), 1, "{path} is asked once");
    }
    let err = http.get_json(&format!("{base}/plain503")).await.unwrap_err();
    assert!(matches!(err, SourceError::Unavailable(_)));
    assert_eq!(site.count("/plain503"), 1);
}

#[tokio::test]
async fn json_that_mentions_captcha_is_not_a_challenge() {
    let (_site, base) = serve(vec![("/api", Reply::json(r#"{"title": "A captcha in Latin"}"#))]).await;
    assert!(http(&quick()).get_json(&format!("{base}/api")).await.is_ok());
}

#[tokio::test]
async fn other_failures_are_plain_request_errors() {
    let (_site, base) = serve(vec![("/api", Reply::status(500)), ("/bad", Reply::text("not json"))]).await;
    let http = http(&quick());
    assert!(matches!(http.get_json(&format!("{base}/api")).await, Err(SourceError::Request(_))));
    assert!(matches!(http.get_json(&format!("{base}/bad")).await, Err(SourceError::Parse(_))));
    assert!(matches!(http.get_json(&format!("{base}/missing")).await, Err(SourceError::Request(_))));
}

#[tokio::test]
async fn the_user_agent_is_generic() {
    let (site, base) = serve(vec![("/a", Reply::json("{}"))]).await;
    http(&quick()).get_json(&format!("{base}/a")).await.unwrap();
    assert!(USER_AGENT.starts_with("manuscript-workshop/"));
    assert!(!USER_AGENT.contains(['@', '(', ';', ' ']), "no contact data: {USER_AGENT}");
    let log = site.log.lock().unwrap();
    assert!(log.iter().all(|l| l.user_agent == USER_AGENT), "robots.txt and the request both send it");
}

#[tokio::test]
async fn private_addresses_are_refused_by_default() {
    let (site, base) = serve(vec![("/a", Reply::json("{}"))]).await;
    let strict = Http::new(&quick()).unwrap();
    let err = strict.get_json(&format!("{base}/a")).await.unwrap_err();
    assert!(matches!(err, SourceError::Blocked(_)), "{err:?}");
    assert!(site.log.lock().unwrap().is_empty());
}

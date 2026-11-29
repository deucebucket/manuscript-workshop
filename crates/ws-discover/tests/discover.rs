//! `Discover`: concurrent sources, failure isolation, dedupe, config.
mod common;
use common::{fixture, quick, serve, Reply, LOCAL};
use std::time::Duration;
use ws_discover::sources::{europeana::Europeana, loc::Loc, wellcome::Wellcome};
use ws_discover::{dedupe, Discover, DiscoverConfig, Hit, Http, Query, Source, SourceError, SourceResult};

fn hit(source: &str, title: &str, manifest: &str) -> Hit {
    Hit {
        source: source.into(),
        title: title.into(),
        institution: None,
        shelfmark: None,
        date: None,
        licence: None,
        thumbnail: None,
        manifest_url: manifest.into(),
        landing_url: None,
    }
}

struct Fake {
    id: &'static str,
    answer: Result<Vec<Hit>, SourceError>,
    delay: Duration,
}

#[async_trait::async_trait]
impl Source for Fake {
    fn id(&self) -> &str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    async fn search(&self, _q: &Query, _http: &Http) -> Result<Vec<Hit>, SourceError> {
        tokio::time::sleep(self.delay).await;
        self.answer.clone()
    }
}

fn fake(id: &'static str, answer: Result<Vec<Hit>, SourceError>) -> Box<dyn Source> {
    Box::new(Fake { id, answer, delay: Duration::from_millis(200) })
}

#[tokio::test]
async fn one_failing_source_does_not_fail_the_search() {
    let sources = vec![
        fake("a", Ok(vec![hit("a", "One", "https://x/1")])),
        fake("b", Err(SourceError::Unavailable("HTTP 429".into()))),
        fake("c", Ok(vec![hit("c", "Two", "https://x/2")])),
    ];
    let d = Discover::with_sources(&quick(), LOCAL, sources, vec![]);
    let started = std::time::Instant::now();
    let results = d.search_all(&Query::new("herbal")).await;
    assert!(started.elapsed() < Duration::from_millis(500), "sources run concurrently");
    assert_eq!(results.iter().map(|r| r.source.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(results[0].hits.len(), 1);
    assert!(results[1].hits.is_empty());
    assert_eq!(results[1].error, Some(SourceError::Unavailable("HTTP 429".into())));
    assert_eq!(results[2].hits[0].title, "Two");
    let json = serde_json::to_value(&results[1]).unwrap();
    assert_eq!(json["error"]["kind"], "unavailable");
}

#[tokio::test]
async fn results_are_deduplicated_by_manifest_url() {
    let sources = vec![
        fake("a", Ok(vec![hit("a", "Same", "https://x/m1"), hit("a", "Other", "https://x/m2")])),
        fake("b", Ok(vec![Hit { institution: Some("Library".into()), ..hit("b", "Same again", "https://x/m1/")}])),
    ];
    let d = Discover::with_sources(&quick(), LOCAL, sources, vec![]);
    let results = d.search_all(&Query::new("q")).await;
    assert_eq!(results[0].hits.len(), 2);
    assert!(results[1].hits.is_empty(), "the later duplicate is dropped");
    assert_eq!(results[0].hits[0].title, "Same", "the first one stays");
    assert_eq!(results[0].hits[0].institution.as_deref(), Some("Library"), "and gains what it lacked");
}

#[test]
fn dedupe_works_within_one_source_too() {
    let mut r = vec![SourceResult {
        source: "a".into(),
        name: "a".into(),
        hits: vec![hit("a", "1", "https://x/m"), hit("a", "2", "https://x/m"), hit("a", "3", "https://x/n")],
        error: None,
    }];
    dedupe(&mut r);
    assert_eq!(r[0].hits.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["1", "3"]);
}

#[tokio::test]
async fn adapters_end_to_end_against_local_servers() {
    let wellcome_body = fixture("wellcome.json").to_string();
    let (wsite, wbase) = serve(vec![("/catalogue/v2/works", Reply::json(wellcome_body))]).await;
    let (lsite, lbase) = serve(vec![("/manuscripts/", Reply::status(429))]).await;
    let (esite, ebase) = serve(vec![("/record/v2/search.json", Reply::json(fixture("europeana.json").to_string()))]).await;
    let sources: Vec<Box<dyn Source>> = vec![
        Box::new(Wellcome::with_base(wbase)),
        Box::new(Loc::with_base(lbase)),
        Box::new(Europeana::with_base(ebase, Some("my-key".into()))),
    ];
    let d = Discover::with_sources(&quick(), LOCAL, sources, vec![]);
    let mut q = Query::new("herbal manuscript");
    q.page = 2;
    q.per_page = 5;
    q.filters.date_from = Some(1400);
    q.filters.date_to = Some(1499);
    let results = d.search_all(&q).await;
    assert_eq!(results[0].hits.len(), 3);
    assert!(matches!(results[1].error, Some(SourceError::Unavailable(_))));
    assert_eq!(results[2].hits.len(), 3);
    assert_eq!(lsite.count("/manuscripts/"), 1, "429 is not retried");

    let wq = wsite.query_of("/catalogue/v2/works");
    for part in ["query=herbal+manuscript", "page=2", "pageSize=5", "production.dates.from=1400-01-01", "production.dates.to=1499-12-31"] {
        assert!(wq.contains(part), "{part} in {wq}");
    }
    let eq = esite.query_of("/record/v2/search.json");
    assert!(eq.contains("wskey=my-key") && eq.contains("rows=5") && eq.contains("start=6"), "{eq}");
    assert!(eq.contains("YEAR%3A%5B1400+TO+1499%5D") || eq.contains("YEAR:%5B1400+TO+1499%5D"), "{eq}");
}

#[tokio::test]
async fn europeana_without_a_key_is_not_configured_and_asks_nobody() {
    let (site, base) = serve(vec![("/record/v2/search.json", Reply::json("{}"))]).await;
    let d = Discover::with_sources(&quick(), LOCAL, vec![Box::new(Europeana::with_base(base, None))], vec![]);
    let results = d.search_all(&Query::new("x")).await;
    assert!(matches!(results[0].error, Some(SourceError::NotConfigured(_))));
    assert!(site.log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_key_stays_out_of_error_messages() {
    let (_site, base) = serve(vec![("/record/v2/search.json", Reply::status(500))]).await;
    let d = Discover::with_sources(&quick(), LOCAL, vec![Box::new(Europeana::with_base(base, Some("secret-key".into())))], vec![]);
    let err = d.search_all(&Query::new("x")).await.remove(0).error.unwrap();
    assert!(!err.to_string().contains("secret-key"), "{err}");
}

#[test]
fn config_section_and_source_selection() {
    #[derive(serde::Deserialize)]
    struct File {
        discover: DiscoverConfig,
    }
    let f: File = toml::from_str("[discover]\nenabled = [\"loc\", \"europeana\", \"nope\", \"loc\"]\neuropeana_key = \"k\"\nmin_interval_ms = 2500\n").unwrap();
    assert_eq!(f.discover.min_interval_ms, 2500);
    assert_eq!(f.discover.europeana_key.as_deref(), Some("k"));
    let d = Discover::new(&f.discover);
    assert_eq!(d.source_ids(), ["loc", "europeana"]);
    assert_eq!(d.unknown_sources(), ["nope"]);

    let default = Discover::new(&DiscoverConfig::default());
    assert_eq!(default.source_ids(), ["wellcome", "loc", "digital-scriptorium"]);
    let empty: File = toml::from_str("[discover]\n").unwrap();
    assert_eq!(empty.discover, DiscoverConfig::default());
}

#[tokio::test]
async fn hostile_hits_are_dropped_and_bad_side_urls_removed() {
    let bad = [
        "file:///etc/passwd",
        "/home/user/x",
        "../x",
        "data:application/json;base64,e30=",
        "http://127.0.0.1/m",
        "http://169.254.169.254/latest/meta-data",
        "http://[::1]/m",
        "http://192.168.0.1/m",
        "ftp://example.org/m",
    ];
    let mut hits: Vec<Hit> = bad.iter().map(|u| hit("a", "bad", u)).collect();
    hits.push(Hit { thumbnail: Some("file:///etc/shadow".into()), landing_url: Some("javascript:alert(1)".into()), ..hit("a", "good", "https://example.org/m") });
    hits.push(Hit { thumbnail: Some("https://example.org/t.jpg".into()), landing_url: Some("https://example.org/r".into()), ..hit("a", "good too", "https://example.org/m2") });
    // The strict policy the apps use.
    let d = Discover::with_sources(&quick(), ws_library::net_policy::NetPolicy::default(), vec![fake("a", Ok(hits))], vec![]);
    let results = d.search_all(&Query::new("x")).await;
    let titles: Vec<&str> = results[0].hits.iter().map(|h| h.title.as_str()).collect();
    assert_eq!(titles, ["good", "good too"]);
    assert_eq!(results[0].hits[0].thumbnail, None);
    assert_eq!(results[0].hits[0].landing_url, None);
    assert_eq!(results[0].hits[1].thumbnail.as_deref(), Some("https://example.org/t.jpg"));
    assert!(matches!(&results[0].error, Some(SourceError::Parse(m)) if m.starts_with("9 result(s) left out")));
}

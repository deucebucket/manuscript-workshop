//! Collections, pages and resolvers are remote data: what they name must never turn into a
//! local file read, and must not reach private addresses.
mod common;
use common::*;
use std::sync::Arc;
use ws_import::resolver::{candidates_from_html, ManifestResolver};
use ws_import::{preview, ImportError, SourceKind};
use ws_library::net_policy::NetPolicy;

const GOOD: &str = "https://example.org/good/manifest";

fn hostile_collection() -> serde_json::Value {
    serde_json::json!({"@context": "http://iiif.io/api/presentation/3/context.json", "type": "Collection", "id": "https://example.org/c", "label": "c", "items": [
        {"type": "Manifest", "id": GOOD, "label": "good"},
        {"type": "Manifest", "id": "file:///etc/passwd"},
        {"type": "Manifest", "id": "/home/user/x"},
        {"type": "Manifest", "id": "../x"},
        {"type": "Manifest", "id": "data:application/json;base64,e30="},
        {"type": "Manifest", "id": "http://127.0.0.1/m"},
        {"type": "Manifest", "id": "http://169.254.169.254/latest/meta-data"},
        {"type": "Manifest", "id": "http://[::1]/m"},
        {"type": "Manifest", "id": "http://10.0.0.5/m"},
        {"type": "Collection", "id": "http://192.168.1.1/sub.json"},
        {"type": "Manifest", "id": "https://example.org/other/manifest", "label": "also good"}
    ]})
}

#[test]
fn hostile_collection_entries_are_dropped_with_one_warning() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("c.json");
    std::fs::write(&file, hostile_collection().to_string()).unwrap();
    // The strict default policy, as the apps use it; the user typed the path of the collection.
    let ctx = ws_import::PreviewCtx { net: NetPolicy::default(), ..Default::default() };
    let plan = preview(&file.to_string_lossy(), &ctx).unwrap();
    assert_eq!(plan.kind, SourceKind::IiifCollection);
    let urls: Vec<&str> = plan.collection_entries.iter().map(|e| e.manifest_url.as_str()).collect();
    assert_eq!(urls, vec![GOOD, "https://example.org/other/manifest"]);
    assert!(plan.warnings.iter().any(|w| w.contains("9 listed item(s) were left out")), "{:?}", plan.warnings);
}

#[test]
fn a_collection_served_over_http_is_filtered_the_same_way() {
    let s = serve(|_| {
        let mut r = Routes::new();
        r.insert("/c".into(), ("application/json".into(), hostile_collection().to_string().into_bytes()));
        r
    });
    let plan = preview(&format!("{}/c", s.base), &preview_ctx()).unwrap();
    // With private addresses allowed (a test server), the non-http forms are dropped; a relative
    // id is not a local path but an address on the collection's own host, so it is kept as such.
    assert!(plan.collection_entries.iter().all(|e| e.manifest_url.starts_with("http")));
    assert!(plan.collection_entries.iter().all(|e| !e.manifest_url.contains("passwd")));
    let on_server = |e: &&ws_import::CollectionEntry| e.manifest_url.starts_with(&s.base);
    assert_eq!(plan.collection_entries.iter().filter(on_server).count(), 2, "{:?}", plan.collection_entries);
    assert!(plan.collection_entries.iter().any(|e| e.manifest_url == format!("{}/home/user/x", s.base)));
    assert_eq!(plan.collection_entries.len(), 8);
}

#[test]
fn a_resolver_cannot_point_the_importer_at_a_local_file() {
    struct Fixed(String);
    impl ManifestResolver for Fixed {
        fn find_manifest(&self, _: &str) -> ws_import::Result<Option<String>> {
            Ok(Some(self.0.clone()))
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("secret.json");
    std::fs::write(&local, fixture("manifest_v2.json")).unwrap();
    for named in [local.to_string_lossy().into_owned(), format!("file://{}", local.display()), "../secret.json".to_string(), "http://127.0.0.1:9/m".to_string()] {
        let mut ctx = preview_ctx();
        ctx.net = NetPolicy::default();
        ctx.resolver = Some(Arc::new(Fixed(named.clone())));
        let err = preview("https://catalogue.example/record/1", &ctx).unwrap_err();
        assert!(matches!(err, ImportError::Refused(_)), "{named}: {err}");
    }
}

#[test]
fn page_candidates_keep_only_web_addresses() {
    let base = reqwest::Url::parse("https://catalogue.example/record/1").unwrap();
    let html = r#"<link rel="alternate" type="application/ld+json" href="file:///etc/passwd">
        <link rel="alternate" type="application/ld+json" href="/iiif/a/manifest">
        <a href="data:text/plain,iiif/manifest.json">x</a>
        <a href="ftp://h/iiif/b/manifest.json">y</a>"#;
    assert_eq!(candidates_from_html(&base, html), vec!["https://catalogue.example/iiif/a/manifest".to_string()]);
}

#[test]
fn preview_remote_only_fetches_and_never_reads_the_file_system() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("secret.json");
    std::fs::write(&local, fixture("manifest_v2.json")).unwrap();
    let path = local.to_string_lossy().into_owned();
    // Anything that could name a local file cannot even be built into a RemoteUrl.
    for s in [path.clone(), format!(" {path}"), format!("file://{path}"), format!("http:{path}"), format!("//{path}"), format!("http://x\n{path}"), format!("\thttp://x{path}")] {
        assert!(ws_import::RemoteUrl::parse(&s).is_none(), "{s:?}");
    }
    // A URL that merely contains the path is a web address: it is requested, not read from disk
    // (the strict policy refuses the loopback host, so nothing is fetched either).
    let url = ws_import::RemoteUrl::parse(&format!("http://127.0.0.1:9{path}")).unwrap();
    let ctx = ws_import::PreviewCtx { net: NetPolicy::default(), ..Default::default() };
    let err = ws_import::preview_remote(&url, &ctx).unwrap_err();
    assert!(err.to_string().contains("network policy"), "{err}");
}

#[test]
fn preview_remote_fetches_manifests_collections_and_pages() {
    let s = iiif_server();
    let ctx = preview_ctx();
    let get = |p: &str| ws_import::preview_remote(&ws_import::RemoteUrl::parse(&format!("{}{p}", s.base)).unwrap(), &ctx).unwrap();
    assert_eq!(get("/v2/manifest").kind, SourceKind::IiifManifest);
    assert_eq!(get("/collection/v2").kind, SourceKind::IiifCollection);
    assert_eq!(get("/page/link").kind, SourceKind::IiifManifest);
}

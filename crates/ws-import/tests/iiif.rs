//! IIIF manifests and collections (v2 and v3), from URLs and from files, and
//! finding a manifest from a web page.
mod common;
use common::*;
use std::sync::Arc;
use ws_import::resolver::{HtmlResolver, ManifestResolver};
use ws_import::{preview, ImportError, MetadataEdits, PageSource, SourceKind};

const V2_LICENCE: &str = "https://creativecommons.org/publicdomain/mark/1.0/";

#[test]
fn v2_manifest_metadata_licence_and_attribution() {
    let s = iiif_server();
    let plan = preview(&format!("{}/v2/manifest", s.base), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::IiifManifest);
    let m = &plan.metadata;
    assert_eq!(m.title.as_deref(), Some("Sample codex"));
    assert_eq!(m.shelfmark.as_deref(), Some("MS Sample 1"));
    assert_eq!(m.institution.as_deref(), Some("Example Library"));
    assert_eq!(m.date.as_deref(), Some("c. 1450"));
    assert_eq!(m.licence.as_deref(), Some(V2_LICENCE));
    assert_eq!(m.attribution.as_deref(), Some("Provided by the Example Library"));
    assert_eq!(m.manifest_id.as_deref(), Some(format!("{}/v2/manifest", s.base).as_str()));
    assert_eq!(m.source_url, m.manifest_id);
    assert_eq!(plan.pages.len(), 2);
    assert_eq!(plan.pages[0].label, "1r");
    assert_eq!(plan.pages[0].source, PageSource::Url(format!("{}/img/1.jpg", s.base)));
    assert_eq!((plan.pages[1].width, plan.pages[1].height), (Some(40), Some(50)));
    assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
}

#[test]
fn v3_manifest_flattens_language_maps() {
    let s = iiif_server();
    let plan = preview(&format!("{}/v3/manifest", s.base), &preview_ctx()).unwrap();
    let m = &plan.metadata;
    assert_eq!(m.title.as_deref(), Some("Sample herbal"));
    assert_eq!(m.shelfmark.as_deref(), Some("MS Sample 2"));
    assert_eq!(m.institution.as_deref(), Some("Example Archive"));
    assert_eq!(m.date.as_deref(), Some("15th century"));
    assert_eq!(m.licence.as_deref(), Some("http://creativecommons.org/licenses/by/4.0/"));
    assert_eq!(m.attribution.as_deref(), Some("Attribution: Digitised by the Example Archive"));
    assert_eq!(plan.pages.len(), 2);
    assert_eq!(plan.pages[1].label, "1v");
}

#[test]
fn manifest_from_a_file_and_missing_licence_warns() {
    let dir = tempfile::tempdir().unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&fixture("manifest_v2.json").replace("{BASE}", "http://127.0.0.1:1")).unwrap();
    v.as_object_mut().unwrap().remove("license");
    v.as_object_mut().unwrap().remove("attribution");
    let path = dir.path().join("m.json");
    std::fs::write(&path, v.to_string()).unwrap();
    let plan = preview(&path.to_string_lossy(), &preview_ctx()).unwrap();
    assert_eq!(plan.metadata.licence, None);
    assert_eq!(plan.metadata.source_url, None);
    assert_eq!(plan.warnings.len(), 2, "{:?}", plan.warnings);
    assert!(plan.warnings[0].contains("no licence"));
}

#[test]
fn v2_collection_lists_manifests_including_sub_collections() {
    let s = iiif_server();
    let plan = preview(&format!("{}/collection/v2", s.base), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::IiifCollection);
    assert!(plan.pages.is_empty());
    let mut got: Vec<(String, String)> = plan.collection_entries.iter().map(|e| (e.label.clone(), e.manifest_url.clone())).collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("Sample codex".to_string(), format!("{}/v2/manifest", s.base)),
            ("Sample herbal".to_string(), format!("{}/v3/manifest", s.base)),
        ]
    );
    // A collection cannot be started directly.
    let env = env();
    assert!(matches!(ws_import::start(plan, MetadataEdits::default(), &env.ctx), Err(ImportError::Refused(_))));
}

#[test]
fn v3_collection_lists_manifests_and_follows_nested_collections() {
    let s = iiif_server();
    let plan = preview(&format!("{}/collection/v3", s.base), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::IiifCollection);
    let urls: Vec<&str> = plan.collection_entries.iter().map(|e| e.manifest_url.as_str()).collect();
    assert_eq!(urls.len(), 3, "{urls:?}");
    assert!(urls.contains(&format!("{}/v3/manifest-nested", s.base).as_str()));
    assert!(plan.collection_entries.iter().any(|e| e.label == "Sample herbal"));
    assert!(plan.collection_entries.iter().any(|e| e.label == "Sample codex"));
}

#[test]
fn full_iiif_import_records_provenance_and_dedupes_by_manifest_id() {
    let s = iiif_server();
    let env = env();
    let url = format!("{}/v2/manifest", s.base);
    let pctx = env.ctx.preview_ctx();
    let plan = preview(&url, &pctx).unwrap();
    assert_eq!(plan.duplicate_of, None);
    let st = done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    assert_eq!((st.done, st.total), (2, 2));
    assert_eq!(st.slug, "sample-codex");

    let ms = env.store.list_manuscripts().unwrap();
    assert_eq!(ms[0].license.as_deref(), Some(V2_LICENCE));
    let prov: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.library.join("manuscripts/sample-codex/provenance.json")).unwrap()).unwrap();
    assert_eq!(prov["metadata"]["licence"], V2_LICENCE);
    assert_eq!(prov["metadata"]["attribution"], "Provided by the Example Library");
    assert_eq!(prov["manifest"]["label"], "Sample codex");
    assert_eq!(prov["pages"].as_array().unwrap().len(), 2);
    assert!(prov["pages"][0]["fetched_ms"].as_i64().unwrap() > 0);

    // Same manifest id again: flagged in the preview, refused by start unless allowed.
    let again = preview(&url, &pctx).unwrap();
    assert_eq!(again.duplicate_of.as_deref(), Some("sample-codex"));
    let err = ws_import::start(again.clone(), MetadataEdits::default(), &env.ctx).unwrap_err();
    assert!(matches!(err, ImportError::Duplicate(ref d) if d == "sample-codex"), "{err}");
    let edits = MetadataEdits { allow_duplicate: true, ..Default::default() };
    let second = done(ws_import::start(again, edits, &env.ctx).unwrap());
    assert_eq!(second.slug, "sample-codex-2");
}

#[test]
fn edits_override_metadata_and_slug() {
    let s = iiif_server();
    let env = env();
    let plan = preview(&format!("{}/v3/manifest", s.base), &preview_ctx()).unwrap();
    let edits = MetadataEdits {
        title: Some("My herbal".into()),
        slug: Some("my-herbal".into()),
        licence: Some("CC0".into()),
        ..Default::default()
    };
    let st = done(ws_import::start(plan, edits, &env.ctx).unwrap());
    assert_eq!(st.slug, "my-herbal");
    let m = &env.store.list_manuscripts().unwrap()[0];
    assert_eq!((m.title.as_str(), m.license.as_deref()), ("My herbal", Some("CC0")));
    let prov: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.library.join("manuscripts/my-herbal/provenance.json")).unwrap()).unwrap();
    // The source's attribution is kept even when the licence was edited.
    assert_eq!(prov["metadata"]["attribution"], "Attribution: Digitised by the Example Archive");
}

#[test]
fn private_addresses_are_refused_by_the_default_policy() {
    let s = iiif_server();
    let mut ctx = preview_ctx();
    ctx.net = Default::default();
    let err = preview(&format!("{}/v2/manifest", s.base), &ctx).unwrap_err();
    assert!(err.to_string().contains("blocked by network policy"), "{err}");
    assert_eq!(s.hit_count("/v2/manifest"), 0);
}

#[test]
fn manifest_found_from_a_page_link_and_from_a_viewer_url() {
    let s = iiif_server();
    let r = HtmlResolver::new(LOCAL, None);
    let from_link = r.find_manifest(&format!("{}/page/link", s.base)).unwrap();
    assert_eq!(from_link, Some(format!("{}/v3/manifest", s.base)));
    let from_href = r.find_manifest(&format!("{}/page/viewer", s.base)).unwrap();
    assert_eq!(from_href, Some(format!("{}/v2/manifest", s.base)));
    let by_param = r.find_manifest(&format!("http://127.0.0.1:1/viewer?manifest={}/v2/manifest", s.base)).unwrap();
    assert_eq!(by_param, Some(format!("{}/v2/manifest", s.base)));
    assert_eq!(r.find_manifest(&format!("{}/page/none", s.base)).unwrap(), None);
}

#[test]
fn page_url_preview_goes_through_the_resolver() {
    let s = iiif_server();
    let plan = preview(&format!("{}/page/link", s.base), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::IiifManifest);
    assert_eq!(plan.metadata.title.as_deref(), Some("Sample herbal"));
    assert_eq!(plan.metadata.source_url.as_deref(), Some(format!("{}/page/link", s.base).as_str()));
    assert!(plan.warnings[0].contains("found on this page"));
    let none = preview(&format!("{}/page/none", s.base), &preview_ctx()).unwrap_err();
    assert!(matches!(none, ImportError::NoManifest(_)), "{none}");
}

#[test]
fn robots_txt_disallow_stops_the_page_fetch() {
    let s = iiif_server();
    let r = HtmlResolver::new(LOCAL, None);
    let err = r.find_manifest(&format!("{}/private/page", s.base)).unwrap_err();
    assert!(matches!(err, ImportError::RobotsDisallowed(_)), "{err}");
    assert_eq!(s.hit_count("/private/page"), 0, "the page itself must not be requested");
    assert_eq!(s.hit_count("/robots.txt"), 1);
    // robots.txt is fetched once per host.
    let _ = r.find_manifest(&format!("{}/private/other", s.base));
    assert_eq!(s.hit_count("/robots.txt"), 1);
    // An allowed path on the same host still works.
    assert!(r.find_manifest(&format!("{}/page/link", s.base)).unwrap().is_some());
}

#[test]
fn a_custom_resolver_plugs_in() {
    struct Fixed(String);
    impl ManifestResolver for Fixed {
        fn find_manifest(&self, _: &str) -> ws_import::Result<Option<String>> {
            Ok(Some(self.0.clone()))
        }
    }
    let s = iiif_server();
    let mut ctx = preview_ctx();
    ctx.resolver = Some(Arc::new(Fixed(format!("{}/v2/manifest", s.base))));
    let plan = preview("https://catalogue.example/record/1", &ctx).unwrap();
    assert_eq!(plan.metadata.title.as_deref(), Some("Sample codex"));
    assert_eq!(plan.metadata.source_url.as_deref(), Some("https://catalogue.example/record/1"));
}

#[test]
fn user_agent_is_generic() {
    assert!(ws_import::USER_AGENT.starts_with("manuscript-workshop/"));
    assert!(!ws_import::USER_AGENT.contains('@'));
}

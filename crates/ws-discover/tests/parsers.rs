//! Each adapter's parser, on responses recorded from the real API (trimmed to public metadata).
mod common;
use common::fixture;
use ws_discover::sources::{digital_scriptorium, europeana, loc, wellcome};
use ws_discover::{Filters, Query, SourceError};

#[test]
fn wellcome_fixture() {
    let hits = wellcome::parse(&fixture("wellcome.json")).unwrap();
    assert_eq!(hits.len(), 3);
    let h = &hits[0];
    assert_eq!(h.source, "wellcome");
    assert!(h.title.starts_with("M0007116: Page from a 14th century herbal"));
    assert_eq!(h.manifest_url, "https://iiif.wellcomecollection.org/presentation/v2/b33220189");
    assert_eq!(h.institution.as_deref(), Some("Wellcome Collection"));
    assert_eq!(h.shelfmark.as_deref(), Some("WT/D/1/20/1/61/4"));
    assert_eq!(h.date.as_deref(), Some("30 July 1940"));
    assert_eq!(h.licence.as_deref(), Some("Public Domain Mark"));
    assert!(h.thumbnail.as_deref().unwrap().ends_with("b33220189_0001.jp2/full/!200,200/0/default.jpg"));
    assert_eq!(h.landing_url.as_deref(), Some("https://wellcomecollection.org/works/z5vfya2e"));
}

#[test]
fn wellcome_skips_works_without_a_manifest_and_rejects_other_shapes() {
    let v = serde_json::json!({"results": [{"id": "x", "title": "t", "items": [{"locations": [{"locationType": {"id": "iiif-image"}, "url": "u"}]}]}]});
    assert!(wellcome::parse(&v).unwrap().is_empty());
    assert!(matches!(wellcome::parse(&serde_json::json!({"error": 1})), Err(SourceError::Parse(_))));
}

#[test]
fn loc_fixture() {
    let hits = loc::parse(&fixture("loc.json")).unwrap();
    assert_eq!(hits.len(), 3, "the non-digitized catalogue record is skipped");
    let h = &hits[1];
    assert_eq!(h.source, "loc");
    assert_eq!(h.manifest_url, "https://www.loc.gov/item/2023429604/manifest.json");
    assert_eq!(h.landing_url.as_deref(), Some("https://www.loc.gov/item/2023429604/"));
    assert_eq!(h.shelfmark.as_deref(), Some("LC Eth. Ms 75 AFS Cage"));
    assert_eq!(h.date.as_deref(), Some("19??"));
    assert_eq!(h.institution.as_deref(), Some("Library of Congress"));
    assert!(h.thumbnail.as_deref().unwrap().starts_with("https://tile.loc.gov/image-services/iiif/"));
    assert_eq!(hits[2].shelfmark, None, "a URL in shelf_id is not a shelfmark");
    assert!(hits.iter().all(|h| h.manifest_url.ends_with("/manifest.json")));
}

#[test]
fn europeana_fixture() {
    let hits = europeana::parse(&fixture("europeana.json")).unwrap();
    assert_eq!(hits.len(), 3);
    let h = &hits[1];
    assert_eq!(h.title, "Herbal (Latin)");
    assert_eq!(h.manifest_url, "https://iiif.europeana.eu/presentation/598/9939757147002711_item_1837757/manifest");
    assert_eq!(h.institution.as_deref(), Some("Leiden University Libraries"));
    assert_eq!(h.licence.as_deref(), Some("http://creativecommons.org/publicdomain/mark/1.0/"));
    assert_eq!(h.landing_url.as_deref(), Some("http://hdl.handle.net/1887.1/item:1837757"));
    assert!(h.thumbnail.is_some());
}

#[test]
fn europeana_reports_a_refused_key() {
    let v = serde_json::json!({"apikey": "x", "success": false, "error": "Invalid API key"});
    let err = europeana::parse(&v).unwrap_err();
    assert!(err.to_string().contains("Invalid API key"));
}

#[test]
fn digital_scriptorium_fixture() {
    let hits = digital_scriptorium::parse(&fixture("digital_scriptorium.json")).unwrap();
    assert_eq!(hits.len(), 3);
    let h = &hits[2];
    assert_eq!(h.title, "Herbal and medical tracts");
    assert_eq!(h.institution.as_deref(), Some("The Huntington Library, Art Museum, and Botanical Gardens"));
    assert_eq!(h.shelfmark.as_deref(), Some("mssHM 26053"));
    assert_eq!(h.date.as_deref(), Some("between 1450 and 1499"));
    assert_eq!(h.manifest_url, "https://cdm16003.contentdm.oclc.org/iiif/p15150coll7:49521/manifest.json");
    assert_eq!(h.landing_url.as_deref(), Some("https://catalog.huntington.org/record=b1862187"));
}

#[test]
fn digital_scriptorium_query_is_escaped_and_paged() {
    let mut q = Query::new("Herbal \"x\" \\ ) } DROP");
    q.page = 3;
    q.per_page = 10;
    q.filters = Filters { language: Some("Latin".into()), ..Filters::default() };
    let s = digital_scriptorium::sparql(&q);
    assert!(s.contains("CONTAINS(LCASE(STR(?title)), \"herbal\")"));
    assert!(s.contains("\"\\\"x\\\"\""), "quotes are escaped: {s}");
    assert!(s.contains("\"\\\\\""), "backslashes are escaped: {s}");
    assert!(s.contains("CONTAINS(LCASE(STR(?lang)), \"latin\")"));
    assert!(s.ends_with("LIMIT 10 OFFSET 20"));
    // The only way out of a literal is an unescaped quote, and there is none.
    let literals: Vec<&str> = s.split("CONTAINS(LCASE(STR(?title)), ").skip(1).collect();
    assert_eq!(literals.len(), 6);
}

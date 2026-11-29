//! CSV/TSV catalogues: column detection, row selection, queued row imports.
mod common;
use common::*;
use std::time::{Duration, Instant};
use ws_import::catalogue::{import_rows, read, Rows};
use ws_import::{preview, ImportError, JobState, SourceKind};

#[test]
fn columns_are_detected_by_values_and_header_synonyms() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list.csv");
    std::fs::write(
        &path,
        "\u{feff}Name,Link,Call Number,Year,Rights,Library,Identifier,Notes\n\
         Alpha,https://example.org/iiif/a/manifest,MS 1,1400,CC0,Lib A,a1,see https://example.org/page\n\
         \"Beta, the second\",https://example.org/b/manifest.json,MS 2,1450,CC-BY,Lib B,b2,\n\
         Gamma,,MS 3,1500,,Lib C,c3,\n",
    )
    .unwrap();
    let cat = read(&path).unwrap();
    let d = &cat.detected;
    assert_eq!((d.manifest, d.title, d.shelfmark, d.date), (Some(1), Some(0), Some(2), Some(3)));
    assert_eq!((d.licence, d.institution, d.id), (Some(4), Some(5), Some(6)));
    assert_eq!(cat.columns[0], "Name");
    assert_eq!(cat.rows.len(), 3);
    assert_eq!(cat.rows[1].title.as_deref(), Some("Beta, the second"));
    assert_eq!(cat.rows[2].manifest_url, None);

    assert_eq!(cat.select(&Rows::All).len(), 3);
    assert_eq!(cat.select(&Rows::Ids(vec!["b2".into(), "zzz".into()]))[0].index, 1);
    assert_eq!(cat.select(&Rows::Indices(vec![0, 2])).len(), 2);

    let plan = preview(&path.to_string_lossy(), &preview_ctx()).unwrap();
    assert_eq!(plan.kind, SourceKind::Catalogue);
    assert_eq!(plan.collection_entries.len(), 2);
    assert!(plan.warnings[0].contains("1 of 3 rows"));
}

#[test]
fn tsv_and_semicolons_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let tsv = dir.path().join("l.tsv");
    std::fs::write(&tsv, "title\tmanifest\nA\thttps://example.org/iiif/x/manifest\n").unwrap();
    assert_eq!(read(&tsv).unwrap().rows[0].manifest_url.as_deref(), Some("https://example.org/iiif/x/manifest"));
    let semi = dir.path().join("l.csv");
    std::fs::write(&semi, "title;url\nA;https://example.org/m/manifest\n").unwrap();
    let cat = read(&semi).unwrap();
    assert_eq!(cat.detected.manifest, Some(1));
}

#[test]
fn fifteen_thousand_rows_read_and_select_quickly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.csv");
    let mut text = String::from("id,title,shelfmark,date,rights,repository,manifest\n");
    for n in 0..15_000 {
        text.push_str(&format!(
            "r{n},Title {n},MS {n},{},CC0,Library {},https://example.org/iiif/{n}/manifest\n",
            1200 + n % 400,
            n % 7
        ));
    }
    std::fs::write(&path, text).unwrap();
    let start = Instant::now();
    let cat = read(&path).unwrap();
    let picked = cat.select(&Rows::Ids((0..500).map(|n| format!("r{}", n * 30)).collect())).len();
    let took = start.elapsed();
    assert_eq!(cat.rows.len(), 15_000);
    assert_eq!(cat.detected.manifest, Some(6));
    assert_eq!(picked, 500);
    assert!(took < Duration::from_secs(5), "took {took:?}");
    assert_eq!(cat.rows[14_999].manifest_url.as_deref(), Some("https://example.org/iiif/14999/manifest"));
}

#[test]
fn selected_rows_queue_one_job_each_with_the_rows_metadata() {
    let s = iiif_server();
    let env = env();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("list.csv");
    std::fs::write(
        &path,
        format!(
            "id,title,shelfmark,rights,manifest\n\
             one,Row title one,RS 1,CC-BY,{b}/v2/manifest\n\
             two,Row title two,RS 2,,{b}/v3/manifest\n\
             three,No manifest,RS 3,,\n",
            b = s.base
        ),
    )
    .unwrap();
    let cat = read(&path).unwrap();
    let results = import_rows(&cat, &Rows::All, &env.ctx);
    assert_eq!(results.len(), 3);
    assert!(matches!(results[2].1, Err(ImportError::Refused(_))));
    let ids: Vec<_> = results.iter().filter_map(|(_, r)| r.as_ref().ok().copied()).collect();
    assert_eq!(ids.len(), 2);
    let statuses: Vec<_> = ids.iter().map(|id| wait(*id)).collect();
    assert!(statuses.iter().all(|s| s.state == JobState::Done), "{statuses:?}");

    let ms = env.store.list_manuscripts().unwrap();
    let one = ms.iter().find(|m| m.title == "Row title one").expect("row title is used");
    assert_eq!(one.license.as_deref(), Some("CC-BY")); // the row's licence wins
    let two = ms.iter().find(|m| m.title == "Row title two").unwrap();
    assert_eq!(two.license.as_deref(), Some("http://creativecommons.org/licenses/by/4.0/")); // the manifest's
    let prov: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.library.join(format!("manuscripts/{}/provenance.json", two.slug))).unwrap()).unwrap();
    assert_eq!(prov["metadata"]["shelfmark"], "RS 2");
    assert_eq!(prov["metadata"]["attribution"], "Attribution: Digitised by the Example Archive");

    // Importing the same rows again is refused as duplicates, not queued.
    let again = import_rows(&cat, &Rows::Indices(vec![0]), &env.ctx);
    assert!(matches!(again[0].1, Err(ImportError::Duplicate(_))));
}

#[test]
fn read_limited_refuses_a_catalogue_with_too_many_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rows.csv");
    let mut text = String::from("title,manifest\n");
    for n in 0..11 {
        text.push_str(&format!("T{n},https://example.org/iiif/{n}/manifest\n"));
    }
    std::fs::write(&path, &text).unwrap();
    assert_eq!(ws_import::catalogue::read_limited(&path, 11).unwrap().rows.len(), 11);
    let err = ws_import::catalogue::read_limited(&path, 10).unwrap_err().to_string();
    assert!(err.contains("more than 10 rows"), "{err}");
    // Blank lines are not rows.
    std::fs::write(&path, format!("{text}\n\n")).unwrap();
    assert!(ws_import::catalogue::read_limited(&path, 11).is_ok());
}

//! IIIF mirror import against a local test server: pages, provenance,
//! events, politeness and import integrity.
mod common {
    pub mod http_server;
}
use common::http_server::*;
use image::ImageFormat;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use ws_core::Source;
use ws_library::folder::import_folder;
use ws_library::mirror::{import_iiif, ManifestSource, USER_AGENT};

#[tokio::test]
async fn imports_fixture_manifest() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    let manifest_url = format!("{base}/manifest.json");

    let report =
        import_iiif(&e.store, &e.library, SLUG, ManifestSource::Url(manifest_url.clone()), LOCAL)
            .await
            .unwrap();
    assert_eq!((report.downloaded, report.skipped), (7, 0));
    assert_eq!(report.failed, vec![]);

    // Every page is in the store, in order, with the hash of the bytes served.
    let pages = e.store.list_pages(SLUG).unwrap();
    assert_eq!(pages.iter().map(|p| p.page.as_str()).collect::<Vec<_>>(), PAGES);
    for (i, page) in pages.iter().enumerate() {
        assert_eq!(page.order, i as u32 + 1);
        assert_eq!((page.image.width, page.image.height), dims[i]);
        assert_eq!(page.image.sha256, sha256_hex(&server.bodies[i]));
        assert_eq!(page.image.rel_path, format!("manuscripts/{SLUG}/source/{:04}-{}.jpg", i + 1, PAGES[i]));
        assert_eq!(std::fs::read(e.library.join(&page.image.rel_path)).unwrap(), server.bodies[i]);
    }
    assert_eq!(pages[2].label, "1r");
    assert_eq!(source_names(&e.library).len(), 7, "only finished originals, no .part files");

    let ms = e.store.list_manuscripts().unwrap();
    assert_eq!(ms.len(), 1);
    assert_eq!((ms[0].slug.as_str(), ms[0].title.as_str()), (SLUG, "Cipher manuscript"));
    assert_eq!(ms[0].source, Source::Iiif { manifest_url: manifest_url.clone() });

    // provenance.json: where the manifest came from, a copy of it, when, and each page's source.
    let prov = provenance(&e.library);
    assert_eq!(prov["source"], serde_json::json!({ "type": "iiif", "manifest_url": manifest_url }));
    assert_eq!(prov["manifest"], local_manifest(&base, &dims));
    assert!(prov["fetched_ms"].as_i64().unwrap() > 0);
    let recorded = prov["pages"].as_array().unwrap();
    assert_eq!(recorded.len(), 7);
    for (i, r) in recorded.iter().enumerate() {
        assert_eq!(r["page"], PAGES[i]);
        assert_eq!(r["source_url"], format!("{base}/img/{}/full/full/0/default.jpg", i + 1));
        assert_eq!(r["bytes"], server.bodies[i].len());
        assert_eq!(r["sha256"], sha256_hex(&server.bodies[i]));
        assert!(r.get("notes").is_none(), "no notes for a clean page: {r}");
    }

    // One `manuscript.imported` event per page.
    let events = imported_events(&e.store);
    assert_eq!(events.len(), 7);
    assert_eq!(events[2]["manuscript"], SLUG);
    assert_eq!(events[2]["page"], "f1r");
    assert_eq!(events[2]["sha256"], sha256_hex(&server.bodies[2]));

    // Politeness: generic User-Agent on every request, never more than 2 downloads at once.
    let agents = server.user_agents.lock().unwrap().clone();
    assert_eq!(agents.len(), 8);
    assert!(agents.iter().all(|a| a == USER_AGENT && a == "manuscript-workshop/0.1"), "{agents:?}");
    assert_eq!(server.max_in_flight.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn dims_mismatch_keeps_file_and_records_actual_dims() {
    let dims = small_dims();
    let mut bodies = jpegs(&dims);
    bodies[1] = encode(33, 21, 9, ImageFormat::Jpeg); // not what the manifest says
    let (server, base) = serve(bodies, &dims).await;
    let e = env();

    let report = import_iiif(
        &e.store,
        &e.library,
        SLUG,
        ManifestSource::Url(format!("{base}/manifest.json")),
        LOCAL,
    )
    .await
    .unwrap();
    assert_eq!((report.downloaded, report.failed.len()), (7, 0));

    let page = e.store.get_page(SLUG, "inside-front-cover").unwrap().unwrap();
    assert_eq!((page.image.width, page.image.height), (33, 21));
    assert_eq!(page.image.sha256, sha256_hex(&server.bodies[1]));
    let prov = provenance(&e.library);
    let (mw, mh) = dims[1];
    assert_eq!(
        prov["pages"][1]["notes"],
        serde_json::json!([format!("dims_mismatch: manifest {mw}x{mh}, file 33x21")])
    );
    assert_eq!((prov["pages"][1]["width"].as_u64(), prov["pages"][1]["height"].as_u64()), (Some(33), Some(21)));
    assert!(prov["pages"][0].get("notes").is_none());
}

#[tokio::test]
async fn non_image_body_is_failed_and_not_saved() {
    let dims = small_dims();
    let mut bodies = jpegs(&dims);
    bodies[4] = b"<html>temporarily unavailable</html>".to_vec();
    let (_server, base) = serve(bodies, &dims).await;
    let e = env();

    let report = import_iiif(
        &e.store,
        &e.library,
        SLUG,
        ManifestSource::Url(format!("{base}/manifest.json")),
        LOCAL,
    )
    .await
    .unwrap();
    assert_eq!((report.downloaded, report.skipped), (6, 0));
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].0, "f2r");
    assert!(report.failed[0].1.contains("not a decodable image"), "{:?}", report.failed);

    let names = source_names(&e.library);
    assert_eq!(names.len(), 6);
    assert!(!names.iter().any(|n| n.starts_with("0005-")), "{names:?}");
    assert!(e.store.get_page(SLUG, "f2r").unwrap().is_none());
}

#[tokio::test]
async fn rejects_unsafe_manuscript_slug() {
    let e = env();
    let r = import_iiif(
        &e.store,
        &e.library,
        "../escape",
        ManifestSource::File(PathBuf::from("unused.json")),
        LOCAL,
    )
    .await;
    assert!(r.is_err());
    assert!(import_folder(&e.store, &e.library, "a/b", "T", Path::new("unused")).is_err());
    assert!(!e.library.exists());
}

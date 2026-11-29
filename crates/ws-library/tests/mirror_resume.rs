//! Resuming an IIIF mirror import (plan Review Focus 2): failed pages
//! leave nothing behind, and a second run fetches only what is missing.
mod common {
    pub mod http_server;
}
use common::http_server::*;
use image::ImageFormat;
use std::time::Duration;
use ws_library::mirror::{import_iiif, import_iiif_with_retry, ManifestSource, RetryPolicy};

#[tokio::test]
async fn resumes_after_failure() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    let manifest_path = e.library.parent().unwrap().join("manifest.json");
    std::fs::write(&manifest_path, local_manifest(&base, &dims).to_string()).unwrap();

    // Image 3 answers 503 once. With no retries, that is one failed page.
    server.fail_next(3, 1);
    let no_retry = RetryPolicy { retries: 0, base_delay: Duration::ZERO };
    let first =
        import_iiif_with_retry(&e.store, &e.library, SLUG, ManifestSource::File(manifest_path.clone()), LOCAL, no_retry)
            .await
            .unwrap();
    assert_eq!((first.downloaded, first.skipped), (6, 0));
    assert_eq!(first.failed.len(), 1);
    assert_eq!(first.failed[0].0, "f1r");
    assert!(first.failed[0].1.contains("503"), "{:?}", first.failed);

    // No file for image 3: neither the original nor a leftover `.part`.
    let names = source_names(&e.library);
    assert_eq!(names.len(), 6);
    assert!(!names.iter().any(|n| n.starts_with("0003-") || n.ends_with(".part")), "{names:?}");
    assert!(e.store.get_page(SLUG, "f1r").unwrap().is_none());
    assert_eq!(e.store.list_pages(SLUG).unwrap().len(), 6);
    assert_eq!(provenance(&e.library)["pages"].as_array().unwrap().len(), 6);
    assert_eq!(imported_events(&e.store).len(), 6);

    // The second run fetches only the missing image.
    let second = import_iiif(&e.store, &e.library, SLUG, ManifestSource::File(manifest_path.clone()), LOCAL)
        .await
        .unwrap();
    assert_eq!((second.downloaded, second.skipped), (1, 6));
    assert_eq!(second.failed, vec![]);
    assert_eq!(server.hits(), vec![1, 1, 2, 1, 1, 1, 1], "finished images are not downloaded again");

    let pages = e.store.list_pages(SLUG).unwrap();
    assert_eq!(pages.iter().map(|p| p.page.as_str()).collect::<Vec<_>>(), PAGES);
    assert_eq!(pages[2].image.sha256, sha256_hex(&server.bodies[2]));
    assert_eq!(std::fs::read(source_file(&e.library, 3, "f1r", "jpg")).unwrap(), server.bodies[2]);
    assert_eq!(source_names(&e.library).len(), 7);
    let prov = provenance(&e.library);
    assert_eq!(prov["source"]["manifest_url"], manifest_path.file_name().unwrap().to_str().unwrap(), "a manifest file is recorded by name");
    assert_eq!(prov["pages"].as_array().unwrap().len(), 7);
    assert_eq!(imported_events(&e.store).len(), 7, "pages already imported do not emit again");
}

#[tokio::test]
async fn retries_transient_errors() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    server.fail_next(3, 2);
    let quick = RetryPolicy { retries: 4, base_delay: Duration::from_millis(5) };
    let report = import_iiif_with_retry(
        &e.store,
        &e.library,
        SLUG,
        ManifestSource::Url(format!("{base}/manifest.json")),
        LOCAL,
        quick,
    )
    .await
    .unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (7, 0, 0));
    assert_eq!(server.hits()[2], 3);
}

#[tokio::test]
async fn rerun_trusts_only_originals_that_still_match() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    let run = || import_iiif(&e.store, &e.library, SLUG, ManifestSource::Url(format!("{base}/manifest.json")), LOCAL);
    assert_eq!(run().await.unwrap().downloaded, 7);

    // An original that no longer has its recorded hash is fetched again.
    let second = source_file(&e.library, 2, "inside-front-cover", "jpg");
    std::fs::write(&second, encode(20, 20, 99, ImageFormat::Jpeg)).unwrap();
    let report = run().await.unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (1, 6, 0));
    assert_eq!(std::fs::read(&second).unwrap(), server.bodies[1]);

    // A changed original whose re-download fails is never trusted later:
    // it is removed, so the next clean run fetches the page again.
    let fourth = source_file(&e.library, 4, "f1v", "jpg");
    let altered = encode(20, 20, 98, ImageFormat::Jpeg);
    std::fs::write(&fourth, &altered).unwrap();
    server.fail_next(4, 1);
    let no_retry = RetryPolicy { retries: 0, base_delay: Duration::ZERO };
    let manifest = ManifestSource::Url(format!("{base}/manifest.json"));
    let report = import_iiif_with_retry(&e.store, &e.library, SLUG, manifest, LOCAL, no_retry).await.unwrap();
    assert_eq!((report.downloaded, report.skipped), (0, 6));
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].0, "f1v");
    assert!(!fourth.exists(), "the altered file does not stay under the final name");
    let report = run().await.unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (1, 6, 0));
    assert_eq!(std::fs::read(&fourth).unwrap(), server.bodies[3]);
    assert_eq!(e.store.get_page(SLUG, "f1v").unwrap().unwrap().image.sha256, sha256_hex(&server.bodies[3]));
    assert_eq!(imported_events(&e.store).len(), 7, "the altered bytes were never imported");

    // Originals from a run that never wrote provenance.json were verified
    // before their rename, so they are kept and recorded.
    std::fs::remove_file(e.library.join(format!("manuscripts/{SLUG}/provenance.json"))).unwrap();
    let report = run().await.unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (0, 7, 0));
    let prov = provenance(&e.library);
    assert_eq!(prov["pages"].as_array().unwrap().len(), 7);
    assert_eq!(prov["pages"][6]["sha256"], sha256_hex(&server.bodies[6]));
    assert_eq!(imported_events(&e.store).len(), 7, "unchanged pages emit no new events");
}

fn recorded_pages(library: &std::path::Path) -> Vec<String> {
    let prov = provenance(library);
    prov["pages"].as_array().unwrap().iter().map(|p| p["page"].as_str().unwrap().to_string()).collect()
}

/// A download is written to `<name>.part`, not to the final name: with a
/// directory squatting on the `.part` path, the page cannot be written.
#[tokio::test]
async fn downloads_are_written_to_a_part_file() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    let original = source_file(&e.library, 3, "f1r", "jpg");
    let part = original.with_file_name("0003-f1r.jpg.part");
    std::fs::create_dir_all(&part).unwrap();

    let manifest = ManifestSource::Url(format!("{base}/manifest.json"));
    let report = import_iiif(&e.store, &e.library, SLUG, manifest, LOCAL).await.unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (6, 0, 1));
    assert_eq!(report.failed[0].0, "f1r");
    assert!(report.failed[0].1.contains("0003-f1r.jpg.part"), "{:?}", report.failed);
    assert_eq!(server.hits()[2], 1, "the image was requested, and a disk error is not retried");

    assert!(!original.exists(), "nothing was written under the final name");
    assert!(e.store.get_page(SLUG, "f1r").unwrap().is_none());
    assert!(!recorded_pages(&e.library).contains(&"f1r".to_string()));
}

/// The rename is the last step: when it fails, the fully downloaded and
/// verified `.part` is removed and the page is not recorded anywhere.
#[tokio::test]
async fn failed_rename_leaves_no_original_and_no_part() {
    let dims = small_dims();
    let (server, base) = serve(jpegs(&dims), &dims).await;
    let e = env();
    let original = source_file(&e.library, 3, "f1r", "jpg");
    let part = original.with_file_name("0003-f1r.jpg.part");
    std::fs::create_dir_all(&original).unwrap(); // a file cannot be renamed onto a directory
    let run = || import_iiif(&e.store, &e.library, SLUG, ManifestSource::Url(format!("{base}/manifest.json")), LOCAL);
    let report = run().await.unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (6, 0, 1));
    assert_eq!(report.failed[0].0, "f1r");
    assert!(report.failed[0].1.contains("0003-f1r.jpg"), "{:?}", report.failed);
    assert_eq!(server.hits()[2], 1, "the image was downloaded in full before the rename was tried");

    assert!(original.is_dir(), "no original took the final name");
    assert!(!part.exists(), "the .part file is cleaned up");
    assert_eq!(source_names(&e.library).len(), 7, "six originals and the blocking directory");
    assert!(e.store.get_page(SLUG, "f1r").unwrap().is_none());
    assert_eq!(recorded_pages(&e.library).len(), 6);
    assert!(!recorded_pages(&e.library).contains(&"f1r".to_string()));
    assert_eq!(imported_events(&e.store).len(), 6);

    // Once the way is clear, the next run fetches just that page.
    std::fs::remove_dir(&original).unwrap();
    let report = run().await.unwrap();
    assert_eq!((report.downloaded, report.skipped, report.failed.len()), (1, 6, 0));
    assert_eq!(std::fs::read(&original).unwrap(), server.bodies[2]);
}

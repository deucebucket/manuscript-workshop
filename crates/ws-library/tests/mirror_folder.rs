//! Folder import: natural page order, byte-for-byte copies, re-runs.
mod common {
    pub mod http_server;
}
use common::http_server::*;
use image::ImageFormat;
use ws_core::Source;
use ws_library::folder::import_folder;

#[test]
fn folder_import_orders_by_natural_name() {
    let e = env();
    let dir = e.library.parent().unwrap().join("scans");
    std::fs::create_dir(&dir).unwrap();
    let p10 = encode(40, 30, 10, ImageFormat::Jpeg);
    let p2 = encode(41, 31, 2, ImageFormat::Jpeg);
    let p1 = encode(42, 32, 1, ImageFormat::Png);
    std::fs::write(dir.join("p10.jpg"), &p10).unwrap();
    std::fs::write(dir.join("p2.jpg"), &p2).unwrap();
    std::fs::write(dir.join("p1.png"), &p1).unwrap();
    std::fs::write(dir.join("notes.txt"), "not a page").unwrap();
    std::fs::write(dir.join("p3.jpg"), "not an image").unwrap();

    let report = import_folder(&e.store, &e.library, SLUG, "Folder Codex", &dir).unwrap();
    assert_eq!((report.downloaded, report.skipped), (3, 0));
    assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
    assert_eq!(report.failed[0].0, "p3");

    let pages = e.store.list_pages(SLUG).unwrap();
    assert_eq!(pages.iter().map(|p| p.page.as_str()).collect::<Vec<_>>(), ["p1", "p2", "p10"]);
    assert_eq!(pages.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["p1", "p2", "p10"]);
    assert!(pages.windows(2).all(|w| w[0].order < w[1].order));
    assert_eq!((pages[0].image.width, pages[0].image.height), (42, 32));
    assert_eq!(pages[0].image.sha256, sha256_hex(&p1));
    assert_eq!(pages[2].image.sha256, sha256_hex(&p10));
    // Originals are copied byte for byte and keep their real format.
    assert!(pages[0].image.rel_path.ends_with("-p1.png"), "{}", pages[0].image.rel_path);
    assert_eq!(std::fs::read(e.library.join(&pages[0].image.rel_path)).unwrap(), p1);
    assert_eq!(std::fs::read(e.library.join(&pages[1].image.rel_path)).unwrap(), p2);
    assert_eq!(source_names(&e.library).len(), 3);

    let ms = e.store.list_manuscripts().unwrap();
    assert_eq!(ms[0].title, "Folder Codex");
    assert_eq!(ms[0].source, Source::Folder { path: dir.file_name().unwrap().to_str().unwrap().to_string() });
    let prov = provenance(&e.library);
    assert_eq!(prov["source"]["type"], "folder");
    assert!(prov["manifest"].is_null());
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert_eq!(prov["pages"][0]["source_url"], format!("{name}/p1.png"));
    assert!(!prov.to_string().contains(dir.parent().unwrap().to_str().unwrap()), "no directory of this machine in the record");
    assert_eq!(prov["pages"][0]["bytes"], p1.len());
    assert_eq!(imported_events(&e.store).len(), 3);

    // Importing the same folder again copies nothing and emits nothing.
    let again = import_folder(&e.store, &e.library, SLUG, "Folder Codex", &dir).unwrap();
    assert_eq!((again.downloaded, again.skipped, again.failed.len()), (0, 3, 1));
    assert_eq!(imported_events(&e.store).len(), 3);
}

//! Import quality: odd canvas labels, one image file, damaged images, the recorded source, and
//! interrupted imports that are listed and resumed.
mod common;
use common::*;
use std::io::Write;
use ws_core::Source;
use ws_import::{interrupted, preview, resume, ImportError, JobState, MetadataEdits};

fn manifest_with_labels(base: &str, labels: &[&str]) -> serde_json::Value {
    let canvases: Vec<serde_json::Value> = labels
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let n = i % 2 + 1;
            serde_json::json!({"@id": format!("{base}/c{i}"), "@type": "sc:Canvas", "label": l, "width": 40, "height": 50,
                "images": [{"resource": {"@id": format!("{base}/img/{n}.jpg"), "width": 40, "height": 50}}]})
        })
        .collect();
    serde_json::json!({"@context": "http://iiif.io/api/presentation/2/context.json", "@id": format!("{base}/m"), "@type": "sc:Manifest",
        "label": "Odd labels", "sequences": [{"@type": "sc:Sequence", "canvases": canvases}]})
}

#[test]
fn canvases_without_a_usable_label_get_p_numbers_and_unique_ids() {
    let s = serve(|base| {
        let mut r = Routes::new();
        let m = manifest_with_labels(base, &["-", "", "  ", "...", "1r", "1r", "-"]);
        r.insert("/m".into(), ("application/json".into(), m.to_string().into_bytes()));
        for n in 1..=2u8 {
            r.insert(format!("/img/{n}.jpg"), ("image/jpeg".into(), jpeg(n)));
        }
        r
    });
    let env = env();
    let plan = preview(&format!("{}/m", s.base), &env.ctx.preview_ctx()).unwrap();
    let st = done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    assert_eq!(st.done, 7);
    let pages = env.store.list_pages("odd-labels").unwrap();
    let ids: Vec<&str> = pages.iter().map(|p| p.page.as_str()).collect();
    assert_eq!(ids, ["p1", "p2", "p3", "p4", "f1r", "f1r-2", "p7"]);
    assert!(pages.iter().all(|p| !p.page.is_empty()));
    // Nothing was written straight into tiles/: every pyramid has its own directory.
    let tiles = env.library.join("manuscripts/odd-labels/tiles");
    let loose: Vec<_> = std::fs::read_dir(&tiles).unwrap().flatten().filter(|e| !e.path().is_dir()).collect();
    assert!(loose.is_empty(), "{loose:?}");
    for p in &pages {
        env.ctx.tiles.original(p).unwrap_or_else(|e| panic!("{}: {e}", p.page));
    }
}

#[test]
fn a_single_image_file_is_a_one_page_manuscript() {
    let env = env();
    let file = env.dir.path().join("my_folio.png");
    write_image(&file, 64, 48, 3);
    let plan = preview(&file.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!((plan.pages.len(), plan.metadata.title.as_deref()), (1, Some("my folio")));
    done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    let ms = env.store.list_manuscripts().unwrap();
    assert!(matches!(&ms[0].source, Source::Image { path } if path.ends_with("my_folio.png")), "{:?}", ms[0].source);
    assert_eq!(env.store.list_pages("my-folio").unwrap().len(), 1);
}

fn two_page_folder(env: &Env) -> std::path::PathBuf {
    let dir = env.dir.path().join("scans");
    std::fs::create_dir_all(&dir).unwrap();
    write_image(&dir.join("p1.jpg"), 64, 48, 1);
    write_image(&dir.join("p2.jpg"), 64, 48, 2);
    dir
}

#[test]
fn a_truncated_jpeg_fails_its_page_and_is_never_stored() {
    let env = env();
    let dir = two_page_folder(&env);
    let good = std::fs::read(dir.join("p2.jpg")).unwrap();
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!(plan.pages.len(), 2);
    // Cut after the preview: the importer must notice at the moment it reads the file.
    std::fs::write(dir.join("p2.jpg"), &good[..good.len() / 2]).unwrap();
    let st = wait(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    assert_eq!(st.state, JobState::Done, "{st:?}");
    assert_eq!(st.failed_pages.len(), 1, "{st:?}");
    assert!(st.failed_pages[0].1.contains("cut short"), "{:?}", st.failed_pages);
    let pages = env.store.list_pages("scans").unwrap();
    assert_eq!(pages.len(), 1, "the damaged page must not be stored");
    assert_eq!(pages[0].label, "p1");
    // And the preview of a damaged folder says so instead of listing the file as a page.
    let again = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!(again.pages.len(), 1);
    assert!(again.warnings.iter().any(|w| w.contains("p2.jpg") && w.contains("cut short")), "{:?}", again.warnings);
}

#[test]
fn other_content_under_an_image_name_is_described() {
    let env = env();
    let dir = two_page_folder(&env);
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    std::fs::write(dir.join("p1.jpg"), b"%PDF-1.4 not a jpeg at all").unwrap();
    std::fs::write(dir.join("p2.jpg"), b"").unwrap();
    let st = wait(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    assert_eq!(st.state, JobState::Failed, "{st:?}");
    let why: Vec<&str> = st.failed_pages.iter().map(|(_, w)| w.as_str()).collect();
    assert!(why.iter().any(|w| w.contains("a PDF")), "{why:?}");
    assert!(why.iter().any(|w| w.contains("empty")), "{why:?}");
}

#[test]
fn the_source_records_its_real_kind_and_a_stable_path() {
    let env = env();
    let zip_path = env.dir.path().join("pages.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
    z.start_file("a.jpg", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&jpeg(1)).unwrap();
    z.finish().unwrap();
    let plan = preview(&zip_path.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    let ms = env.store.list_manuscripts().unwrap();
    assert_eq!(ms[0].source, Source::Zip { path: "pages.zip".into() }, "only the file's own name is recorded");
    let prov = std::fs::read_to_string(env.library.join("manuscripts/pages/provenance.json")).unwrap();
    assert!(prov.contains("\"type\": \"zip\""), "{prov}");
    let home = env.dir.path().to_string_lossy().into_owned();
    assert!(!prov.contains(&home), "provenance.json holds a directory of this machine: {prov}");
    assert!(prov.contains("\"source_url\": \"pages.zip!/a.jpg\""), "{prov}");

    // A source inside the library is recorded by its name too.
    let inside = env.library.join("incoming");
    std::fs::create_dir_all(&inside).unwrap();
    write_image(&inside.join("x.png"), 32, 32, 9);
    let plan = preview(&inside.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    let m = env.store.list_manuscripts().unwrap().into_iter().find(|m| m.slug == "incoming").unwrap();
    assert_eq!(m.source, Source::Folder { path: "incoming".into() });
}

fn fake_a_kill(env: &Env, slug: &str) {
    let path = env.library.join("manuscripts").join(slug).join("import-journal.json");
    let mut j: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    j["state"] = "running".into();
    j["pid"] = u32::MAX.into(); // no such process
    std::fs::write(&path, j.to_string()).unwrap();
}

#[test]
fn an_interrupted_import_is_listed_and_resumed_without_refetching_stored_pages() {
    let env = env();
    let dir = two_page_folder(&env);
    let good = std::fs::read(dir.join("p2.jpg")).unwrap();
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    std::fs::write(dir.join("p2.jpg"), &good[..good.len() / 2]).unwrap();
    let st = wait(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    assert_eq!(st.failed_pages.len(), 1);
    assert!(interrupted(&env.library).is_empty(), "a finished import is not interrupted");

    // The kill: the journal says it was running, and its process is gone. A partial pyramid too.
    fake_a_kill(&env, "scans");
    let p1 = env.store.list_pages("scans").unwrap().remove(0);
    std::fs::remove_file(env.library.join("manuscripts/scans/tiles").join(&p1.page).join(ws_tiles::SOURCE_SHA_FILE)).unwrap();
    // A new process has no memory of the pyramid: a fresh cache sees only what is on disk.
    let mut ctx = env.ctx.clone();
    ctx.tiles = ws_tiles::TileCache::new(&env.library, env.dir.path().join("layers2"), 64 << 20);
    assert!(ctx.tiles.original(&p1).is_err());
    let before = std::fs::read_to_string(env.library.join("manuscripts/scans/provenance.json")).unwrap();
    let fetched_before: serde_json::Value = serde_json::from_str(&before).unwrap();

    let list = interrupted(&env.library);
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].slug.as_str(), list[0].total), ("scans", 2));

    // The file is repaired; resume imports the missing page and keeps the stored one.
    std::fs::write(dir.join("p2.jpg"), &good).unwrap();
    let st = done(resume("scans", &ctx).unwrap());
    assert_eq!((st.done, st.failed_pages.len()), (2, 0), "{st:?}");
    assert_eq!(env.store.list_pages("scans").unwrap().len(), 2);
    let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(env.library.join("manuscripts/scans/provenance.json")).unwrap()).unwrap();
    assert_eq!(after["pages"][0]["fetched_ms"], fetched_before["pages"][0]["fetched_ms"], "the stored page was not read again");
    for p in env.store.list_pages("scans").unwrap() {
        ctx.tiles.original(&p).unwrap_or_else(|e| panic!("{}: {e}", p.page));
    }
    assert!(interrupted(&env.library).is_empty());
    assert!(matches!(resume("scans", &env.ctx), Err(ImportError::Refused(_))), "a finished import has nothing to resume");
    assert!(matches!(resume("nothing-here", &env.ctx), Err(ImportError::NoSuchImport(_))));
}

#[test]
fn a_collection_with_relative_ids_lists_its_manuscripts_and_sub_collections() {
    let s = serve(|base| {
        let mut r = Routes::new();
        let top = serde_json::json!({"type": "Collection", "id": format!("{base}/iiif/top.json"), "label": "Top", "items": [
            {"type": "Manifest", "id": "ms1/manifest", "label": "Relative one"},
            {"type": "Collection", "id": "sub/list.json", "label": "Nested"},
        ]});
        let sub = serde_json::json!({"type": "Collection", "id": "list.json", "label": "Nested", "items": [
            {"type": "Manifest", "id": "../ms2/manifest", "label": "Relative two"},
        ]});
        r.insert("/iiif/top.json".into(), ("application/json".into(), top.to_string().into_bytes()));
        r.insert("/iiif/sub/list.json".into(), ("application/json".into(), sub.to_string().into_bytes()));
        r
    });
    let plan = preview(&format!("{}/iiif/top.json", s.base), &preview_ctx()).unwrap();
    let urls: Vec<&str> = plan.collection_entries.iter().map(|e| e.manifest_url.as_str()).collect();
    assert_eq!(urls.len(), 2, "{:?} {:?}", plan.collection_entries, plan.warnings);
    assert!(urls.contains(&format!("{}/iiif/ms1/manifest", s.base).as_str()), "{urls:?}");
    assert!(urls.contains(&format!("{}/iiif/ms2/manifest", s.base).as_str()), "{urls:?}");
    assert!(plan.warnings.iter().all(|w| !w.contains("left out")), "{:?}", plan.warnings);
}

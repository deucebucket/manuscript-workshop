//! A local import end to end, dedupe by image hashes, jobs, and remove.
mod common;
use common::*;
use std::path::Path;
use ws_core::{AnnotationKind, Author, NewAnnotation};
use ws_import::{preview, remove, ImportError, JobState, MetadataEdits};

fn make_folder(root: &Path) -> std::path::PathBuf {
    let dir = root.join("sample_pages");
    std::fs::create_dir_all(&dir).unwrap();
    for (n, name) in ["p10.png", "p2.png", "p1.png"].iter().enumerate() {
        write_image(&dir.join(name), 64 + n as u32 * 8, 48, n as u8);
    }
    dir
}

fn kinds(env: &Env) -> Vec<String> {
    env.store.events_since(0, 10_000).unwrap().into_iter().map(|e| e.kind).collect()
}

#[test]
fn local_folder_import_end_to_end() {
    let env = env();
    let dir = make_folder(env.dir.path());
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!(plan.metadata.title.as_deref(), Some("sample pages"));
    let edits = MetadataEdits {
        licence: Some("Public domain".into()),
        attribution: Some("Photographed by the owner".into()),
        institution: Some("Home library".into()),
        ..Default::default()
    };
    let id = ws_import::start(plan, edits, &env.ctx).unwrap();
    let st = done(id);
    assert_eq!(st.slug, "sample-pages");
    assert_eq!((st.done, st.total, st.phase.as_str()), (3, 3, "done"));
    assert!(st.failed_pages.is_empty() && st.error.is_none());
    assert!(ws_import::jobs().iter().any(|j| j.id == id));

    // Store rows, in natural order.
    let pages = env.store.list_pages("sample-pages").unwrap();
    let labels: Vec<&str> = pages.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(labels, ["p1", "p2", "p10"]);
    assert_eq!(env.store.list_manuscripts().unwrap()[0].license.as_deref(), Some("Public domain"));

    // Originals copied into the library layout, provenance with licence.
    for p in &pages {
        assert!(env.library.join(&p.image.rel_path).is_file(), "{}", p.image.rel_path);
    }
    let prov: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env.library.join("manuscripts/sample-pages/provenance.json")).unwrap()).unwrap();
    assert_eq!(prov["metadata"]["licence"], "Public domain");
    assert_eq!(prov["metadata"]["attribution"], "Photographed by the owner");
    assert_eq!(prov["metadata"]["institution"], "Home library");
    assert_eq!(prov["pages"].as_array().unwrap().len(), 3);
    assert!(prov["fetched_ms"].as_i64().unwrap() > 0);

    // Tiles were built for every page.
    for p in &pages {
        env.ctx.tiles.original(p).unwrap_or_else(|e| panic!("{}: {e}", p.page));
    }

    // Progress events, then done.
    let events = env.store.events_since(0, 10_000).unwrap();
    let mine: Vec<_> = events
        .iter()
        .filter(|e| e.kind.starts_with("import.") && e.payload["job"] == id.0)
        .collect();
    assert!(mine.iter().any(|e| e.kind == "import.progress" && e.payload["phase"] == "pages"));
    let last_progress = mine.iter().rev().find(|e| e.kind == "import.progress").unwrap();
    assert_eq!((last_progress.payload["done"].as_u64(), last_progress.payload["total"].as_u64()), (Some(3), Some(3)));
    assert_eq!(last_progress.payload["phase"], "tiles");
    let end = mine.last().unwrap();
    assert_eq!((end.kind.as_str(), end.payload["pages"].as_u64()), ("import.done", Some(3)));
    assert_eq!(end.payload["slug"], "sample-pages");
    assert!(mine.len() <= 12, "progress is throttled, got {} events", mine.len());
    assert_eq!(kinds(&env).iter().filter(|k| *k == "manuscript.imported").count(), 3);
}

#[test]
fn duplicate_by_image_hashes_even_under_other_names() {
    let env = env();
    let dir = make_folder(env.dir.path());
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!(plan.duplicate_of, None);
    done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());

    // The same images, different folder and file names.
    let copy = env.dir.path().join("another_name");
    std::fs::create_dir_all(&copy).unwrap();
    for (from, to) in [("p1.png", "a.png"), ("p2.png", "b.png"), ("p10.png", "c.png")] {
        std::fs::copy(dir.join(from), copy.join(to)).unwrap();
    }
    let plan = preview(&copy.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    assert_eq!(plan.duplicate_of.as_deref(), Some("sample-pages"));
    let err = ws_import::start(plan.clone(), MetadataEdits::default(), &env.ctx).unwrap_err();
    assert!(matches!(err, ImportError::Duplicate(_)));
    let ok = MetadataEdits { allow_duplicate: true, ..Default::default() };
    assert_eq!(done(ws_import::start(plan, ok, &env.ctx).unwrap()).slug, "another-name");

    // A different set is not a duplicate.
    let other = env.dir.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    write_image(&other.join("x.png"), 30, 30, 99);
    assert_eq!(preview(&other.to_string_lossy(), &env.ctx.preview_ctx()).unwrap().duplicate_of, None);
}

#[test]
fn slug_conflicts_and_bad_slugs() {
    let env = env();
    let dir = make_folder(env.dir.path());
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    let bad = MetadataEdits { slug: Some("../escape".into()), ..Default::default() };
    assert!(ws_import::start(plan.clone(), bad, &env.ctx).is_err());
    let named = MetadataEdits { slug: Some("mine".into()), ..Default::default() };
    done(ws_import::start(plan.clone(), named.clone(), &env.ctx).unwrap());
    let again = MetadataEdits { allow_duplicate: true, ..named };
    assert!(matches!(ws_import::start(plan, again, &env.ctx), Err(ImportError::SlugTaken(_))));
}

#[test]
fn cancel_stops_a_queued_or_running_job() {
    let env = env();
    let dir = make_folder(env.dir.path());
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    let id = ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap();
    let asked = ws_import::cancel(id);
    let st = wait(id);
    // The job may have finished before the request landed; either way it is over.
    assert!(matches!(st.state, JobState::Cancelled | JobState::Done), "{st:?}");
    if asked && st.state == JobState::Cancelled {
        assert!(kinds(&env).contains(&"import.failed".to_string()));
    }
    assert!(!ws_import::cancel(id), "a finished job cannot be cancelled");
}

#[test]
fn a_page_that_is_not_an_image_fails_alone() {
    let env = env();
    let dir = make_folder(env.dir.path());
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    // The file changes between preview and import.
    std::fs::write(dir.join("p2.png"), b"not an image").unwrap();
    let st = done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    assert_eq!(st.failed_pages.len(), 1);
    assert_eq!(st.failed_pages[0].0, "p2");
    assert_eq!(env.store.list_pages(&st.slug).unwrap().len(), 2);
}

#[test]
fn remove_deletes_rows_and_directory_and_reports_what_is_left() {
    let env = env();
    let dir = make_folder(env.dir.path());
    let plan = preview(&dir.to_string_lossy(), &env.ctx.preview_ctx()).unwrap();
    let st = done(ws_import::start(plan, MetadataEdits::default(), &env.ctx).unwrap());
    let slug = st.slug;
    let ann = NewAnnotation {
        manuscript: slug.clone(),
        page: "p1".into(),
        region: None,
        kind: AnnotationKind::Note,
        body: "keep me".into(),
        tags: vec![],
        parent: None,
        fields: None,
    };
    env.store.create_annotation(&ann, &Author::User("reader".into())).unwrap();
    let ms_dir = env.library.join("manuscripts").join(&slug);
    assert!(ms_dir.join("tiles").is_dir());

    let report = remove(&slug, &env.ctx).unwrap();
    assert_eq!((report.pages_removed, report.manuscript_removed, report.directory_removed), (3, true, true));
    assert_eq!((report.annotations_left, report.records_left), (1, 0));
    assert!(env.store.list_manuscripts().unwrap().is_empty());
    assert!(env.store.list_pages(&slug).unwrap().is_empty());
    assert!(!ms_dir.exists());
    // The annotation is kept, never deleted silently.
    assert_eq!(env.store.list_annotations(&slug, "p1").unwrap().len(), 1);
    let ev = env.store.events_since(0, 10_000).unwrap().into_iter().rev().find(|e| e.kind == "import.removed").unwrap();
    assert_eq!((ev.payload["slug"].as_str(), ev.payload["pages"].as_u64(), ev.payload["annotations"].as_u64()), (Some(slug.as_str()), Some(3), Some(1)));

    assert!(matches!(remove(&slug, &env.ctx), Err(ImportError::NoSuchManuscript(_))));
}

#[test]
fn remove_refuses_anything_outside_the_library() {
    let env = env();
    // A slug that tries to leave the library.
    assert!(remove("../outside", &env.ctx).is_err());
    assert!(remove("a/b", &env.ctx).is_err());
    assert!(remove("", &env.ctx).is_err());

    // A manuscript directory that is a link out of the library is never followed.
    let outside = env.dir.path().join("precious");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"), "x").unwrap();
    std::fs::create_dir_all(env.library.join("manuscripts")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, env.library.join("manuscripts/linked")).unwrap();
        let err = remove("linked", &env.ctx).unwrap_err();
        assert!(matches!(err, ImportError::Refused(_)), "{err}");
        assert!(outside.join("keep.txt").is_file());
    }
    assert!(outside.join("keep.txt").is_file());
}

use ws_core::{AnnotationKind, Author, ImageVersion, Manuscript, NewAnnotation, Page, Source};
use ws_store::{Store, EVENT_IMPORT_REMOVED};

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("t.db")).unwrap();
    (dir, s)
}

fn seed(s: &Store, slug: &str) {
    s.upsert_manuscript(&Manuscript {
        slug: slug.into(),
        title: "T".into(),
        source: Source::Folder { path: "x".into() },
        license: None,
        imported_ms: 1,
    })
    .unwrap();
    for (i, p) in ["a", "b"].iter().enumerate() {
        s.upsert_page(&Page {
            manuscript: slug.into(),
            page: p.to_string(),
            label: p.to_string(),
            order: i as u32,
            image: ImageVersion { sha256: format!("h{i}"), width: 1, height: 1, rel_path: "r".into() },
        })
        .unwrap();
    }
}

#[test]
fn remove_deletes_rows_in_one_step_and_counts_what_stays() {
    let (_d, s) = store();
    seed(&s, "one");
    seed(&s, "two");
    let note = NewAnnotation {
        manuscript: "one".into(),
        page: "a".into(),
        region: None,
        kind: AnnotationKind::Note,
        body: "n".into(),
        tags: vec![],
        parent: None,
        fields: None,
    };
    s.create_annotation(&note, &Author::User("u".into())).unwrap();
    assert_eq!(s.manuscript_refs("one").unwrap().annotations, 1);

    let r = s.remove_manuscript("one", &Author::Agent("importer".into())).unwrap();
    assert_eq!((r.pages, r.manuscript, r.left_behind.annotations), (2, true, 1));
    assert!(s.list_pages("one").unwrap().is_empty());
    assert_eq!(s.list_manuscripts().unwrap().len(), 1);
    assert_eq!(s.list_pages("two").unwrap().len(), 2);
    assert_eq!(s.list_annotations("one", "a").unwrap().len(), 1);
    let ev = s.events_since_kind(0, 10, Some(EVENT_IMPORT_REMOVED)).unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].payload["pages"], 2);

    // Removing what is not there still records nothing false: zero rows, manuscript false.
    let again = s.remove_manuscript("one", &Author::Agent("importer".into())).unwrap();
    assert_eq!((again.pages, again.manuscript), (0, false));
}

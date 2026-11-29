//! A page and its `manuscript.imported` event are written together or not at all.
use rusqlite::Connection;
use serde_json::json;
use tempfile::TempDir;
use ws_core::{Author, ImageVersion, Manuscript, Page, Source};
use ws_store::Store;

fn open() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("w.db")).unwrap();
    s.upsert_manuscript(&Manuscript {
        slug: "ms-a".into(),
        title: "Sample Manuscript".into(),
        source: Source::Folder { path: "scans".into() },
        license: None,
        imported_ms: 1,
    })
    .unwrap();
    (d, s)
}

fn page(sha256: &str) -> Page {
    Page {
        manuscript: "ms-a".into(),
        page: "f1r".into(),
        label: "1r".into(),
        order: 1,
        image: ImageVersion { sha256: sha256.into(), width: 10, height: 20, rel_path: "x.jpg".into() },
    }
}

fn importer() -> Author {
    Author::Agent("importer".into())
}

/// Make every insert into `table` fail, through a second connection.
fn break_inserts(dir: &TempDir, table: &str) {
    let conn = Connection::open(dir.path().join("w.db")).unwrap();
    conn.execute_batch(&format!(
        "CREATE TRIGGER break_{table} BEFORE INSERT ON {table}
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END;"
    ))
    .unwrap();
}

#[test]
fn emits_only_when_the_page_is_new_or_changed() {
    let (_d, s) = open();
    let (changed, event) = s.upsert_page_with_event(&page("aa"), &importer(), json!({"page": "f1r"})).unwrap();
    let event = event.unwrap();
    assert!(changed);
    assert_eq!((event.kind.as_str(), &event.author), ("manuscript.imported", &importer()));
    assert_eq!(event.payload, json!({"page": "f1r"}));
    assert_eq!(s.get_page("ms-a", "f1r").unwrap(), Some(page("aa")));

    // Same page again: nothing written, nothing emitted.
    assert_eq!(s.upsert_page_with_event(&page("aa"), &importer(), json!({})).unwrap(), (false, None));
    assert_eq!(s.events_since(0, 10).unwrap(), vec![event.clone()]);

    // A changed image version is a change.
    let (changed, second) = s.upsert_page_with_event(&page("bb"), &importer(), json!({"v": 2})).unwrap();
    assert!(changed);
    assert_eq!(s.get_page("ms-a", "f1r").unwrap(), Some(page("bb")));
    assert_eq!(s.events_since(0, 10).unwrap(), vec![event, second.unwrap()]);
}

#[test]
fn no_page_without_its_event() {
    let (d, s) = open();
    break_inserts(&d, "events");
    assert!(s.upsert_page_with_event(&page("aa"), &importer(), json!({})).is_err());
    assert_eq!(s.get_page("ms-a", "f1r").unwrap(), None, "the page was rolled back with its event");
    assert_eq!(s.events_since(0, 10).unwrap(), vec![]);
}

#[test]
fn no_event_without_its_page() {
    let (d, s) = open();
    break_inserts(&d, "pages");
    assert!(s.upsert_page_with_event(&page("aa"), &importer(), json!({})).is_err());
    assert_eq!(s.events_since(0, 10).unwrap(), vec![]);
    assert_eq!(s.get_page("ms-a", "f1r").unwrap(), None);

    // A page whose manuscript does not exist is refused, and emits nothing.
    let mut orphan = page("aa");
    orphan.manuscript = "missing".into();
    assert!(s.upsert_page_with_event(&orphan, &importer(), json!({})).is_err());
    assert_eq!(s.events_since(0, 10).unwrap(), vec![]);
}

#[test]
fn a_changed_page_keeps_its_old_version_when_the_event_fails() {
    let (d, s) = open();
    s.upsert_page_with_event(&page("aa"), &importer(), json!({})).unwrap();
    break_inserts(&d, "events");
    assert!(s.upsert_page_with_event(&page("bb"), &importer(), json!({})).is_err());
    assert_eq!(s.get_page("ms-a", "f1r").unwrap(), Some(page("aa")));
    assert_eq!(s.events_since(0, 10).unwrap().len(), 1);
}

#[test]
fn empty_and_path_like_page_ids_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("t.db")).unwrap();
    store
        .upsert_manuscript(&Manuscript { slug: "ms".into(), title: "T".into(), source: Source::Folder { path: "x".into() }, license: None, imported_ms: 0 })
        .unwrap();
    for bad in ["", "  ", "a/b", "..", ".hidden", "a\\b", "a\nb", "../x"] {
        let page = Page {
            manuscript: "ms".into(),
            page: bad.into(),
            label: "l".into(),
            order: 1,
            image: ImageVersion { sha256: "00".into(), width: 1, height: 1, rel_path: "x".into() },
        };
        assert!(store.upsert_page(&page).is_err(), "{bad:?} must be refused");
    }
    assert!(store.list_pages("ms").unwrap().is_empty());
}

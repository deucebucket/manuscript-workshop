use tempfile::TempDir;
use ws_core::*;
use ws_store::Store;

fn open() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("w.db")).unwrap();
    (d, s)
}

fn new_ann(parent: Option<i64>) -> NewAnnotation {
    NewAnnotation {
        manuscript: "ms-a".into(),
        page: "f1r".into(),
        region: Some(Region { image: "ab".into(), shape: Shape::Point { x: 0.5, y: 0.5 } }),
        kind: AnnotationKind::Note,
        body: "hello".into(),
        tags: vec!["t1".into(), "t2".into()],
        parent,
        fields: None,
    }
}

fn reader() -> Author {
    Author::User("reader".into())
}

#[test]
fn annotation_write_emits_event_atomically() {
    let (_d, s) = open();
    let (a, e) = s.create_annotation(&new_ann(None), &reader()).unwrap();
    assert_eq!(e.kind, "annotation.created");
    assert_eq!(e.payload["id"], a.id);
    assert_eq!(e.author, reader());
    assert_eq!(a.author, reader());
    assert_eq!(a.tags, vec!["t1".to_string(), "t2".to_string()]);
    let ev = s.events_since(0, 100).unwrap();
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0], e);
}

#[test]
fn events_are_gapless() {
    let (_d, s) = open();
    for _ in 0..50 {
        s.create_annotation(&new_ann(None), &reader()).unwrap();
    }
    let ev = s.events_since(0, 100).unwrap();
    assert_eq!(ev.len(), 50);
    for w in ev.windows(2) {
        assert_eq!(w[1].seq, w[0].seq + 1);
    }
    assert_eq!(s.events_since(ev[9].seq, 5).unwrap().len(), 5);
}

#[test]
fn token_roundtrip() {
    let (d, s) = open();
    let t = s.add_agent_token("helper-agent").unwrap();
    assert_eq!(s.resolve_token(&t).unwrap(), Some(Author::Agent("helper-agent".into())));
    assert_eq!(s.resolve_token("wrong").unwrap(), None);
    drop(s);
    // plaintext must not appear anywhere in the db files
    for entry in std::fs::read_dir(d.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(t.len()).any(|w| w == t.as_bytes()));
    }
}

#[test]
fn parent_must_exist() {
    let (_d, s) = open();
    assert!(s.create_annotation(&new_ann(Some(999)), &reader()).is_err());
    assert!(s.events_since(0, 10).unwrap().is_empty());
    let (p, _) = s.create_annotation(&new_ann(None), &reader()).unwrap();
    assert!(s.create_annotation(&new_ann(Some(p.id)), &reader()).is_ok());
}

#[test]
fn backup_restores() {
    let (d, s) = open();
    s.create_annotation(&new_ann(None), &reader()).unwrap();
    s.create_annotation(&new_ann(None), &Author::Agent("x".into())).unwrap();
    let dest = d.path().join("backup.db");
    s.backup_to(&dest).unwrap();
    let copy = Store::open(&dest).unwrap();
    assert_eq!(
        copy.list_annotations("ms-a", "f1r").unwrap(),
        s.list_annotations("ms-a", "f1r").unwrap()
    );
    assert_eq!(copy.events_since(0, 10).unwrap().len(), 2);
}

#[test]
fn update_annotation_emits_event() {
    let (_d, s) = open();
    let (a, _) = s.create_annotation(&new_ann(None), &reader()).unwrap();
    let who = Author::Agent("x".into());
    let (u, e) = s
        .update_annotation(a.id, Some("new".into()), Some("resolved".into()), Some(vec!["z".into()]), &who)
        .unwrap();
    assert_eq!(u.body, "new");
    assert_eq!(u.status.as_deref(), Some("resolved"));
    assert_eq!(u.tags, vec!["z".to_string()]);
    assert_eq!(u.author, reader());
    assert_eq!(e.kind, "annotation.updated");
    assert_eq!(e.author, who);
    assert_eq!(e.payload["id"], a.id);
    assert!(s.update_annotation(12345, None, None, None, &who).is_err());
}

fn ms() -> Manuscript {
    Manuscript {
        slug: "ms-a".into(),
        title: "Sample Manuscript".into(),
        source: Source::Iiif { manifest_url: "u".into() },
        license: None,
        imported_ms: 1,
    }
}

fn pg(p: &str, order: u32) -> Page {
    Page {
        manuscript: "ms-a".into(),
        page: p.into(),
        label: p.into(),
        order,
        image: ImageVersion { sha256: "ab".into(), width: 10, height: 20, rel_path: "x.jpg".into() },
    }
}

#[test]
fn manuscripts_and_pages_upsert_and_list() {
    let (_d, s) = open();
    s.upsert_manuscript(&ms()).unwrap();
    let mut m2 = ms();
    m2.title = "Changed".into();
    s.upsert_manuscript(&m2).unwrap();
    assert_eq!(s.list_manuscripts().unwrap(), vec![m2]);
    s.upsert_page(&pg("f2r", 2)).unwrap();
    s.upsert_page(&pg("f1r", 1)).unwrap();
    let pages = s.list_pages("ms-a").unwrap();
    assert_eq!(pages.iter().map(|p| p.page.as_str()).collect::<Vec<_>>(), ["f1r", "f2r"]);
    assert_eq!(s.get_page("ms-a", "f1r").unwrap(), Some(pg("f1r", 1)));
    assert_eq!(s.get_page("ms-a", "nope").unwrap(), None);
}

#[test]
fn append_event_roundtrip() {
    let (_d, s) = open();
    assert_eq!(s.last_event_seq().unwrap(), 0);
    let e = s.append_event(&reader(), "focus", serde_json::json!({"page":"f1r"})).unwrap();
    assert_eq!(e.seq, 1);
    assert_eq!(s.last_event_seq().unwrap(), 1);
    assert_eq!(s.events_since(0, 10).unwrap(), vec![e]);
}

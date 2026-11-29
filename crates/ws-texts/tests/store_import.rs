mod common;
use common::*;
use ws_core::{Author, Manuscript, Source, TextLayer, COLLECTION_TEXT};
use ws_store::Store;
use ws_texts::{align, import, parse, to_layers, Format, TextError};

fn setup() -> (tempfile::TempDir, Store, Vec<ws_core::Page>) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("w.db")).unwrap();
    s.upsert_manuscript(&Manuscript { slug: "ms".into(), title: "T".into(), source: Source::Folder { path: "x".into() }, license: None, imported_ms: 0 }).unwrap();
    let pages = two_pages("f1r", "f1v", "a.png", "b.png");
    for p in &pages {
        s.upsert_page(p).unwrap();
    }
    (d, s, pages)
}

#[test]
fn import_writes_text_records_and_is_idempotent() {
    let (_d, s, pages) = setup();
    let parsed = parse(&fixture("ivtff.txt"), Format::Ivtff).unwrap();
    let layers = to_layers(&parsed, &align(&parsed, &pages), &pages, "Transliteration");
    let who = Author::Agent("import".into());
    let first = import(&s, "ms", "diplomatic", &layers, &who).unwrap();
    assert_eq!((first.written, first.unchanged), (2, 0));
    let rec = s.get_record(COLLECTION_TEXT, "ms", &TextLayer::key("diplomatic", "p1")).unwrap().unwrap();
    assert_eq!(rec.page.as_deref(), Some("p1"));
    assert_eq!(rec.body["label"], "Transliteration");
    assert_eq!(rec.body["lines"][1]["text"], "line.two !");
    assert_eq!(rec.version, 1);
    let second = import(&s, "ms", "diplomatic", &layers, &who).unwrap();
    assert_eq!((second.written, second.unchanged), (0, 2));
    assert_eq!(s.get_record(COLLECTION_TEXT, "ms", &TextLayer::key("diplomatic", "p1")).unwrap().unwrap().version, 1);
}

#[test]
fn import_refuses_bad_layer_names_and_unknown_pages() {
    let (_d, s, pages) = setup();
    let parsed = parse(&fixture("plain.txt"), Format::PlainText).unwrap();
    let layers = to_layers(&parsed, &align(&parsed, &pages), &pages, "T");
    let who = Author::Agent("import".into());
    for bad in ["", "a@b", "has space"] {
        assert!(matches!(import(&s, "ms", bad, &layers, &who), Err(TextError::Invalid(_))), "{bad:?}");
    }
    let stray = vec![("nope".to_string(), layers[0].1.clone())];
    assert!(matches!(import(&s, "ms", "x", &stray, &who), Err(TextError::Invalid(_))));
    assert!(s.get_record(COLLECTION_TEXT, "ms", &TextLayer::key("x", "p1")).unwrap().is_none());
}

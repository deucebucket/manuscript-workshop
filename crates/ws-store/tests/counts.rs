//! Counts are append-only; the latest row per field wins.
use rusqlite::Connection;
use tempfile::TempDir;
use ws_core::{Author, CountChange};
use ws_store::{Store, EVENT_COUNTS_UPDATED};

fn open() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("w.db")).unwrap();
    (d, s)
}

fn ch(field: &str, value: Option<i64>, note: Option<&str>) -> CountChange {
    CountChange { field: field.into(), value, note: note.map(String::from), data: None }
}

fn reader() -> Author {
    Author::User("reader".into())
}

#[test]
fn round_trip_and_latest_wins() {
    let (d, s) = open();
    let ev = s.set_counts("ms", "f1r", &[ch("a", Some(3), Some("rough")), ch("b", Some(1), None)], &reader()).unwrap().unwrap();
    assert_eq!(ev.kind, EVENT_COUNTS_UPDATED);
    assert_eq!(ev.payload["fields"], serde_json::json!(["a", "b"]));
    s.set_counts("ms", "f1r", &[ch("a", Some(5), None)], &Author::Agent("x".into())).unwrap();
    let got = s.page_counts("ms", "f1r").unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].field.as_str(), got[0].value), ("a", Some(5)));
    assert_eq!(got[0].note.as_deref(), Some("rough"), "a missing note keeps the old one");
    assert_eq!(got[0].author.to_string(), "agent:x");
    // The history is kept: three rows, not two.
    let n: i64 = Connection::open(d.path().join("w.db")).unwrap().query_row("SELECT COUNT(*) FROM page_measurements", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 3);
}

#[test]
fn unchanged_writes_nothing_and_null_clears() {
    let (_d, s) = open();
    s.set_counts("ms", "p", &[ch("a", Some(2), None)], &reader()).unwrap();
    let seq = s.last_event_seq().unwrap();
    assert!(s.set_counts("ms", "p", &[ch("a", Some(2), None)], &reader()).unwrap().is_none());
    assert_eq!(s.last_event_seq().unwrap(), seq);
    s.set_counts("ms", "p", &[ch("a", None, Some(""))], &reader()).unwrap();
    let got = s.page_counts("ms", "p").unwrap();
    assert_eq!((got[0].value, got[0].note.clone()), (None, None));
}

#[test]
fn scoped_per_page_and_manuscript_and_validated() {
    let (_d, s) = open();
    s.set_counts("ms", "p1", &[ch("a", Some(1), None)], &reader()).unwrap();
    s.set_counts("ms", "p2", &[ch("a", Some(2), None)], &reader()).unwrap();
    s.set_counts("other", "p1", &[ch("a", Some(9), None)], &reader()).unwrap();
    assert_eq!(s.page_counts("ms", "p1").unwrap()[0].value, Some(1));
    assert_eq!(s.manuscript_counts("ms").unwrap().len(), 2);
    assert!(s.set_counts("ms", "p1", &[ch("a", Some(-1), None)], &reader()).is_err());
    assert!(s.set_counts("ms", "p1", &[ch("a", Some(2_000_000), None)], &reader()).is_err());
    assert_eq!(s.page_counts("ms", "p1").unwrap()[0].value, Some(1), "a rejected batch writes nothing");
}

#[test]
fn migration_applies_to_an_existing_v1_database() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("w.db");
    {
        let c = Connection::open(&path).unwrap();
        c.execute_batch(include_str!("../migrations/0001_init.sql")).unwrap();
        c.execute_batch("PRAGMA user_version = 1").unwrap();
    }
    let s = Store::open(&path).unwrap();
    s.set_counts("ms", "p", &[ch("a", Some(1), None)], &reader()).unwrap();
    assert_eq!(s.page_counts("ms", "p").unwrap().len(), 1);
}

#[test]
fn detail_is_stored_compared_and_kept_in_history() {
    let (_d, s) = open();
    let items = serde_json::json!({"items": [{"label": "left vine", "value": 6}, {"value": 12}]});
    let c = CountChange { field: "leaves".into(), value: Some(18), note: None, data: Some(items.clone()) };
    assert!(s.set_counts("ms", "f4v", std::slice::from_ref(&c), &reader()).unwrap().is_some());
    assert!(s.set_counts("ms", "f4v", &[c], &reader()).unwrap().is_none(), "same detail writes nothing");
    let got = s.page_counts("ms", "f4v").unwrap();
    assert_eq!(got[0].data, Some(items));
    s.set_counts("ms", "f4v", &[ch("leaves", Some(20), None)], &reader()).unwrap();
    assert_eq!(s.page_counts("ms", "f4v").unwrap()[0].data, None, "a plain number drops the detail");
    let hist = s.page_count_history("ms", "f4v", 10).unwrap();
    assert_eq!(hist.iter().map(|m| m.value).collect::<Vec<_>>(), [Some(20), Some(18)]);
}

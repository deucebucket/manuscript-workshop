//! Versioned records and chat messages.
use serde_json::json;
use tempfile::TempDir;
use ws_core::Author;
use ws_store::{PagePolicy, Precondition, RecordWrite, Store, StoreError, EVENT_CHAT_MESSAGE, EVENT_RECORD_UPDATED};

fn open() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("w.db")).unwrap();
    (d, s)
}

fn agent() -> Author {
    Author::Agent("sync".into())
}

fn w<'a>(key: &'a str, page: Option<&'a str>, body: serde_json::Value) -> RecordWrite<'a> {
    RecordWrite { collection: "finding", manuscript: "ms", key, page, body }
}

#[test]
fn put_is_idempotent_and_versions_changes() {
    let (_d, s) = open();
    let (r, ev) = s.put_record(&w("finding-1", None, json!({"title": "a"})), &agent()).unwrap();
    assert_eq!(r.version, 1);
    let ev = ev.expect("first write emits");
    assert_eq!(ev.kind, EVENT_RECORD_UPDATED);
    assert_eq!(ev.payload, json!({"collection": "finding", "manuscript": "ms", "key": "finding-1", "page": null}));
    // Same body again: nothing written, no event, same version.
    let (r2, ev2) = s.put_record(&w("finding-1", None, json!({"title": "a"})), &agent()).unwrap();
    assert!(ev2.is_none());
    assert_eq!(r2.version, 1);
    // Changed body: new version; history keeps both.
    let (r3, ev3) = s.put_record(&w("finding-1", None, json!({"title": "b"})), &agent()).unwrap();
    assert!(ev3.is_some());
    assert_eq!((r3.version, r3.body["title"].clone()), (2, json!("b")));
    let hist = s.record_history("finding", "ms", "finding-1").unwrap();
    assert_eq!(hist.len(), 2);
    assert_eq!(hist[0].body["title"], json!("a"));
    // Moving to a page is a change too.
    let (r4, ev4) = s.put_record(&w("finding-1", Some("f1r"), json!({"title": "b"})), &agent()).unwrap();
    assert!(ev4.is_some());
    assert_eq!(r4.page.as_deref(), Some("f1r"));
}

#[test]
fn list_filters_by_page_and_hides_deleted() {
    let (_d, s) = open();
    s.put_record(&w("g", None, json!({"t": 1})), &agent()).unwrap();
    s.put_record(&w("p1", Some("f1r"), json!({"t": 2})), &agent()).unwrap();
    s.put_record(&w("p2", Some("f2r"), json!({"t": 3})), &agent()).unwrap();
    s.put_record(&RecordWrite { collection: "test", manuscript: "ms", key: "g", page: None, body: json!({}) }, &agent()).unwrap();
    assert_eq!(s.list_records("finding", "ms", None).unwrap().len(), 3);
    let on = s.list_records("finding", "ms", Some("f1r")).unwrap();
    assert_eq!(on.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["p1"]);
    assert!(s.list_records("finding", "other", None).unwrap().is_empty());
    let ev = s.delete_record("finding", "ms", "p1", &agent()).unwrap();
    assert!(ev.is_some());
    assert!(s.list_records("finding", "ms", Some("f1r")).unwrap().is_empty());
    assert!(s.delete_record("finding", "ms", "p1", &agent()).unwrap().is_none(), "deleting twice writes nothing");
    assert!(s.delete_record("finding", "ms", "nope", &agent()).is_err());
    // A record moved off a page is no longer listed there.
    s.put_record(&w("p2", Some("f3r"), json!({"t": 3})), &agent()).unwrap();
    assert!(s.list_records("finding", "ms", Some("f2r")).unwrap().is_empty());
    // Re-creating after delete works.
    let (r, _) = s.put_record(&w("p1", Some("f1r"), json!({"t": 2})), &agent()).unwrap();
    assert_eq!(r.version, 3);
    assert!(s.get_record("finding", "ms", "p1").unwrap().is_some());
}

#[test]
fn body_must_be_an_object() {
    let (_d, s) = open();
    assert!(s.put_record(&w("k", None, json!([1])), &agent()).is_err());
    assert!(s.put_record(&w("", None, json!({})), &agent()).is_err());
}

#[test]
fn chat_messages_group_by_conversation() {
    let (_d, s) = open();
    let reader = Author::User("reader".into());
    let (m1, ev) = s.add_chat_message("c1", &reader, "user", "hello", json!({"page_id": "ms/f1r"})).unwrap();
    assert_eq!(ev.kind, EVENT_CHAT_MESSAGE);
    assert_eq!(ev.payload, json!({"conversation": "c1", "id": m1.id, "role": "user"}));
    s.add_chat_message("c1", &Author::Model("assistant".into()), "assistant", "hi", json!({})).unwrap();
    s.add_chat_message("c2", &reader, "user", "second chat", json!({})).unwrap();
    let msgs = s.chat_messages("c1").unwrap();
    assert_eq!(msgs.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["hello", "hi"]);
    assert_eq!(msgs[0].meta["page_id"], json!("ms/f1r"));
    let convs = s.chat_conversations(&reader).unwrap();
    assert_eq!(convs.len(), 2);
    assert!(s.chat_conversations(&Author::User("ana".into())).unwrap().is_empty(), "only the owner's");
    assert_eq!(s.chat_owner("c1").unwrap(), Some(reader.clone()));
    assert_eq!(s.chat_owner("none").unwrap(), None);
    assert_eq!(convs[0].id, "c2", "newest first");
    assert_eq!(convs[1].title, "hello");
    assert_eq!(convs[1].messages, 2);
    assert!(s.add_chat_message("c1", &reader, "system", "x", json!({})).is_err(), "role is checked");
}

fn on_page(p: &str) -> Precondition {
    Precondition { page: PagePolicy::MustBe(Some(p.into())), version: None }
}

#[test]
fn put_if_page_is_checked_in_the_write_transaction() {
    let (_d, s) = open();
    // New record: the page precondition passes.
    s.put_record_if(&w("k", Some("pA"), json!({"v": 1})), &agent(), &on_page("pA")).unwrap();
    // The caller read the record on pA; another writer then moves it to pB.
    s.put_record(&w("k", Some("pB"), json!({"v": 2})), &agent()).unwrap();
    let seq = s.last_event_seq().unwrap();
    let err = s.put_record_if(&w("k", Some("pA"), json!({"v": 3})), &agent(), &on_page("pA")).unwrap_err();
    assert!(matches!(err, StoreError::Conflict(_)), "{err}");
    let cur = s.get_record("finding", "ms", "k").unwrap().unwrap();
    assert_eq!((cur.page.as_deref(), cur.body, cur.version), (Some("pB"), json!({"v": 2}), 2));
    assert_eq!(s.last_event_seq().unwrap(), seq, "a conflict writes no event");
    // A deleted record keeps its page and is still guarded.
    s.delete_record("finding", "ms", "k", &agent()).unwrap();
    assert!(matches!(s.put_record_if(&w("k", Some("pA"), json!({})), &agent(), &on_page("pA")), Err(StoreError::Conflict(_))));
}

#[test]
fn put_if_version_mismatch_conflicts() {
    let (_d, s) = open();
    s.put_record(&w("k", None, json!({"v": 1})), &agent()).unwrap();
    s.put_record(&w("k", None, json!({"v": 2})), &agent()).unwrap();
    let stale = Precondition { page: PagePolicy::Any, version: Some(1) };
    assert!(matches!(s.put_record_if(&w("k", None, json!({"v": 3})), &agent(), &stale), Err(StoreError::Conflict(_))));
    assert_eq!(s.get_record("finding", "ms", "k").unwrap().unwrap().body, json!({"v": 2}));
    let fresh = Precondition { page: PagePolicy::Any, version: Some(2) };
    s.put_record_if(&w("k", None, json!({"v": 3})), &agent(), &fresh).unwrap();
    // A version precondition on a record that does not exist fails.
    assert!(matches!(s.put_record_if(&w("nope", None, json!({})), &agent(), &fresh), Err(StoreError::Conflict(_))));
}

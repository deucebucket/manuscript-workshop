mod common;
use common::*;
use serde_json::json;
use ws_addon::{HostApi, Manifest};
use ws_core::Author;
use ws_store::RecordWrite;

fn api(perms: &str, fields: &[&str]) -> (tempfile::TempDir, ws_store::Store, HostApi) {
    let (d, s) = store();
    let m = Manifest::parse(&format!("id = \"t\"\nname = \"T\"\nversion = \"1\"\napi = 0\n[permissions]\n{perms}\n")).unwrap();
    let mut a = HostApi::new(s.clone(), &m, m.granted(), json!({"fields": fields}));
    a.set_ctx(ctx("reader"));
    (d, s, a)
}

#[test]
fn denied_without_permission() {
    let (_d, _s, mut a) = api("", &["a"]);
    let args = json!({"manuscript": MS, "page": PG, "field": "a", "value": 1});
    assert_eq!(a.call("page.get", args.clone()).unwrap_err(), "permission denied: read:pages");
    assert_eq!(a.call("pages.list", args.clone()).unwrap_err(), "permission denied: read:pages");
    assert_eq!(a.call("counts.get", args.clone()).unwrap_err(), "permission denied: read:counts");
    assert_eq!(a.call("counts.set", args.clone()).unwrap_err(), "permission denied: write:counts");
    assert_eq!(a.call("overlay.meta", args.clone()).unwrap_err(), "permission denied: read:overlays");
    assert_eq!(a.call("records.get", json!({"collection": "addon.t", "key": "k"})).unwrap_err(), "permission denied: read:records:addon.t");
    assert_eq!(a.call("records.put", json!({"collection": "addon.t", "key": "k", "body": {}})).unwrap_err(), "permission denied: write:records:addon.t");
    assert_eq!(a.call("nope", json!({})).unwrap_err(), "unknown fn");
    assert_eq!(a.call("host.info", json!({})).unwrap()["addon"], "t");
}

#[test]
fn counts_field_must_be_configured() {
    let (_d, s, mut a) = api("read = [\"counts\"]\nwrite = [\"counts\"]", &["a"]);
    let set = |f: &str| json!({"manuscript": MS, "page": PG, "field": f, "value": 2});
    assert!(a.call("counts.set", set("b")).unwrap_err().contains("not configured"));
    assert!(s.page_counts(MS, PG).unwrap().is_empty());
    assert_eq!(a.call("counts.set", set("a")).unwrap()["changed"], true);
    assert_eq!(a.call("counts.get", json!({"manuscript": MS, "page": PG})).unwrap(), json!({"a": 2}));
    assert!(a.call("counts.set", json!({"manuscript": MS, "page": PG, "field": "a", "value": "x"})).is_err());
}

#[test]
fn records_only_own_collection() {
    let (_d, s, mut a) = api("read = [\"records:addon.t\"]\nwrite = [\"records:addon.t\"]", &[]);
    for c in ["finding", "addon.other", "overlay"] {
        assert!(a.call("records.put", json!({"collection": c, "key": "k", "body": {"x": 1}})).is_err(), "{c}");
        assert!(a.call("records.get", json!({"collection": c, "key": "k"})).is_err(), "{c}");
    }
    let r = a.call("records.put", json!({"collection": "addon.t", "manuscript": MS, "key": "k", "body": {"x": 1}})).unwrap();
    assert_eq!(r["version"], 1);
    let got = a.call("records.get", json!({"collection": "addon.t", "manuscript": MS, "key": "k"})).unwrap();
    assert_eq!(got["body"], json!({"x": 1, "on_behalf_of": "reader"}));
    assert_eq!(s.get_record("addon.t", MS, "k").unwrap().unwrap().author.to_string(), "agent:addon-t");
}

#[test]
fn page_reads_and_log() {
    let (_d, _s, mut a) = api("read = [\"pages\", \"overlays\"]", &[]);
    assert_eq!(a.call("page.get", json!({"manuscript": MS, "page": PG})).unwrap()["width"], 10);
    assert_eq!(a.call("pages.list", json!({"manuscript": MS})).unwrap().as_array().unwrap().len(), 1);
    assert!(a.call("page.get", json!({"manuscript": MS, "page": "zz"})).is_err());
    assert_eq!(a.call("overlay.meta", json!({"manuscript": MS, "page": PG})).unwrap(), json!([]));
    a.call("log", json!({"msg": "hello"})).unwrap();
    assert_eq!(a.take_log(), vec!["hello"]);
}

#[test]
fn writes_bound_to_current_page() {
    let (_d, s, mut a) = api("read = [\"counts\", \"records:addon.t\"]\nwrite = [\"counts\", \"records:addon.t\"]", &["a"]);
    let set = |ms: &str, pg: &str| json!({"manuscript": ms, "page": pg, "field": "a", "value": 1});
    for (m, p) in [(MS, "other"), ("other", PG)] {
        assert_eq!(a.call("counts.set", set(m, p)).unwrap_err(), "write outside the current page");
    }
    let rec = |ms: &str| json!({"collection": "addon.t", "manuscript": ms, "key": "k", "body": {}});
    assert_eq!(a.call("records.put", rec("other")).unwrap_err(), "write outside the current page");
    assert!(a.call("counts.set", set(MS, PG)).is_ok());
    assert!(a.call("counts.set", json!({"field": "a", "value": 2})).is_ok(), "args default to the context");
    // Records record who the add-on acted for.
    a.call("records.put", rec(MS)).unwrap();
    let body = s.get_record("addon.t", MS, "k").unwrap().unwrap().body;
    assert_eq!(body["on_behalf_of"], "reader");
    // Reads may cross pages.
    assert!(a.call("counts.get", json!({"manuscript": "other", "page": "x"})).is_ok());
}

#[test]
fn no_page_in_context_needs_write_any_page() {
    for (perms, ok) in [("write = [\"counts\"]", false), ("write = [\"counts\", \"any-page\"]", true)] {
        let (_d, s, mut a) = api(perms, &["a"]);
        a.set_ctx(ws_addon::Ctx::system());
        let r = a.call("counts.set", json!({"manuscript": MS, "page": PG, "field": "a", "value": 1}));
        assert_eq!(r.is_ok(), ok, "{r:?}");
        if !ok {
            assert_eq!(r.unwrap_err(), "write outside the current page");
            assert!(s.page_counts(MS, PG).unwrap().is_empty());
        } else {
            assert_eq!(s.page_counts(MS, PG).unwrap()[0].author.to_string(), "agent:addon-t");
        }
    }
}

#[test]
fn keyed_record_writes_cannot_reach_other_pages() {
    for any in [false, true] {
        let perms = format!("read = [\"records:addon.t\"]\nwrite = [\"records:addon.t\"{}]", if any { ", \"any-page\"" } else { "" });
        let (_d, s, mut a) = api(&perms, &[]);
        let other = Author::User("someone".into());
        let w = RecordWrite { collection: "addon.t", manuscript: MS, key: "k", page: Some("pB"), body: json!({"v": 1}) };
        s.put_record(&w, &other).unwrap();
        // Dispatched on page A (PG), no `page` arg: the key belongs to page B.
        let r = a.call("records.put", json!({"collection": "addon.t", "key": "k", "body": {"v": 2}}));
        let rec = s.get_record("addon.t", MS, "k").unwrap().unwrap();
        if any {
            r.unwrap();
            assert_eq!((rec.body["v"].clone(), rec.page.as_deref()), (json!(2), Some("pB")), "page of the record is kept");
        } else {
            assert_eq!(r.unwrap_err(), "write outside the current page");
            assert_eq!((rec.body, rec.version, rec.author), (json!({"v": 1}), 1, other));
        }
        // A deleted record keeps its page and is protected the same way.
        s.delete_record("addon.t", MS, "k", &Author::User("someone".into())).unwrap();
        let r = a.call("records.put", json!({"collection": "addon.t", "key": "k", "body": {"v": 3}}));
        assert_eq!(r.is_ok(), any);
    }
}

#[test]
fn new_record_without_page_arg_is_stored_on_context_page() {
    let (_d, s, mut a) = api("write = [\"records:addon.t\"]", &[]);
    a.call("records.put", json!({"collection": "addon.t", "key": "n", "body": {}})).unwrap();
    assert_eq!(s.get_record("addon.t", MS, "n").unwrap().unwrap().page.as_deref(), Some(PG));
}

#[test]
fn log_lines_are_capped_per_event() {
    let (_d, _s, mut a) = api("", &[]);
    for i in 0..5000 {
        a.call("log", json!({"msg": format!("line {i}")})).unwrap();
    }
    let log = a.take_log();
    assert_eq!(log.len(), 201, "200 lines plus one truncation note");
    assert_eq!(log[199], "line 199");
    assert!(log[200].contains("truncated"));
    a.call("log", json!({"msg": "again"})).unwrap();
    assert_eq!(a.take_log(), vec!["again"], "the cap is per event");
}

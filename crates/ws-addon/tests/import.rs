//! `import.preview`, `import.start` and `discover.search`: permissions, plan ownership, and the
//! host without an importer.
mod common;
use common::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use ws_addon::{describe_permission, AddonHost, HostApi, ImportHandle, Manifest};
use ws_core::Author;

/// Keeps plans by id with their owner, and records what it was asked.
/// One `start` call: owner, plan id, edits, author, on behalf of.
type Started = (String, String, Value, String, Option<String>);

#[derive(Default)]
struct Stub {
    plans: Mutex<HashMap<String, String>>,
    started: Mutex<Vec<Started>>,
}

impl ImportHandle for Stub {
    fn preview(&self, owner: &str, input: &str) -> Result<Value, String> {
        let id = format!("plan-{}", self.plans.lock().unwrap().len() + 1);
        self.plans.lock().unwrap().insert(id.clone(), owner.to_string());
        Ok(json!({"plan_id": id, "plan": {"input": input}}))
    }
    fn start(&self, owner: &str, plan_id: &str, edits: Value, author: &Author, on_behalf: Option<&str>) -> Result<Value, String> {
        if self.plans.lock().unwrap().get(plan_id).map(String::as_str) != Some(owner) {
            return Err("no such plan".into());
        }
        self.started.lock().unwrap().push((owner.into(), plan_id.into(), edits, author.to_string(), on_behalf.map(String::from)));
        Ok(json!({"job": {"id": 7}}))
    }
    fn search(&self, query: &str, source: Option<&str>, page: u32) -> Result<Value, String> {
        Ok(json!({"q": query, "source": source, "page": page}))
    }
}

fn api(id: &str, perms: &str, stub: Option<&Arc<Stub>>) -> (tempfile::TempDir, HostApi) {
    let (d, s) = store();
    let m = Manifest::parse(&format!("id = \"{id}\"\nname = \"T\"\nversion = \"1\"\napi = 0\n[permissions]\n{perms}\n")).unwrap();
    let mut a = HostApi::new(s, &m, m.granted(), json!({}));
    a.set_ctx(ctx("reader"));
    if let Some(stub) = stub {
        a.set_importer(Some(stub.clone() as Arc<dyn ImportHandle>));
    }
    (d, a)
}

#[test]
fn denied_without_the_permission() {
    let stub = Arc::new(Stub::default());
    let (_d, mut a) = api("t", "", Some(&stub));
    assert_eq!(a.call("import.preview", json!({"input": "https://example.org/m"})).unwrap_err(), "permission denied: write:import");
    assert_eq!(a.call("import.start", json!({"plan_id": "plan-1"})).unwrap_err(), "permission denied: write:import");
    assert_eq!(a.call("discover.search", json!({"q": "x"})).unwrap_err(), "permission denied: read:discover");
    // One permission does not give the other.
    let (_d, mut b) = api("t", "read = [\"discover\"]", Some(&stub));
    assert!(b.call("discover.search", json!({"q": "x"})).is_ok());
    assert_eq!(b.call("import.preview", json!({"input": "https://example.org/m"})).unwrap_err(), "permission denied: write:import");
    assert!(stub.plans.lock().unwrap().is_empty());
}

#[test]
fn preview_then_start_with_its_own_plan() {
    let stub = Arc::new(Stub::default());
    let (_d, mut a) = api("alpha", "write = [\"import\"]", Some(&stub));
    let p = a.call("import.preview", json!({"input": "https://example.org/iiif/manifest.json"})).unwrap();
    assert_eq!(p["plan"]["input"], "https://example.org/iiif/manifest.json");
    let job = a.call("import.start", json!({"plan_id": p["plan_id"], "edits": {"title": "T"}})).unwrap();
    assert_eq!(job["job"]["id"], 7);
    let started = stub.started.lock().unwrap();
    assert_eq!(started[0], ("addon:alpha".into(), "plan-1".into(), json!({"title": "T"}), "agent:addon-alpha".into(), Some("reader".into())));
    drop(started);
    // The plan is spent; a missing argument is named.
    assert!(a.call("import.start", json!({"plan_id": "plan-1"})).is_err());
    assert_eq!(a.call("import.preview", json!({})).unwrap_err(), "missing argument: input");
}

#[test]
fn another_addons_plan_id_is_refused_even_by_a_permissive_handle() {
    // A handle that never checks owners: the host function itself refuses ids its add-on did not get.
    struct Lax;
    impl ImportHandle for Lax {
        fn preview(&self, _: &str, _: &str) -> Result<Value, String> {
            Ok(json!({"plan_id": "p"}))
        }
        fn start(&self, _: &str, _: &str, _: Value, _: &Author, _: Option<&str>) -> Result<Value, String> {
            Ok(json!({"job": 1}))
        }
        fn search(&self, _: &str, _: Option<&str>, _: u32) -> Result<Value, String> {
            Ok(json!([]))
        }
    }
    let lax: Arc<dyn ImportHandle> = Arc::new(Lax);
    let (_d1, mut a) = api("a", "write = [\"import\"]", None);
    let (_d2, mut b) = api("b", "write = [\"import\"]", None);
    a.set_importer(Some(lax.clone()));
    b.set_importer(Some(lax));
    a.call("import.preview", json!({"input": "https://example.org/m"})).unwrap();
    assert!(b.call("import.start", json!({"plan_id": "p"})).unwrap_err().contains("no such plan"));
    assert!(a.call("import.start", json!({"plan_id": "p"})).is_ok());
}

#[test]
fn without_an_importer_the_functions_say_so() {
    let (_d, mut a) = api("t", "read = [\"discover\"]\nwrite = [\"import\"]", None);
    for (f, args) in [("import.preview", json!({"input": "x"})), ("import.start", json!({"plan_id": "x"})), ("discover.search", json!({"q": "x"}))] {
        assert_eq!(a.call(f, args).unwrap_err(), "import not available", "{f}");
    }
}

#[test]
fn search_passes_its_arguments_and_the_new_permissions_are_described() {
    let stub = Arc::new(Stub::default());
    let (_d, mut a) = api("t", "read = [\"discover\"]", Some(&stub));
    assert_eq!(a.call("discover.search", json!({"q": "herbal", "source": "x", "page": 3})).unwrap(), json!({"q": "herbal", "source": "x", "page": 3}));
    assert_eq!(a.call("discover.search", json!({"q": "herbal"})).unwrap()["page"], 1);
    assert_eq!(describe_permission("write:import"), "add new manuscripts to the library (downloads images)");
    assert!(!describe_permission("read:discover").starts_with("unknown"));
}

/// Calls `import.preview` on every UI event and logs what it got.
struct Caller;

impl ws_addon_sdk::Addon for Caller {
    fn handle(&mut self, event: ws_addon_sdk::Event, host: &mut dyn ws_addon_sdk::Host) -> ws_addon_sdk::Reply {
        let mut reply = ws_addon_sdk::Reply::default();
        if let ws_addon_sdk::Event::UiEvent { .. } = event {
            let got = host.call("import.preview", json!({"input": "https://example.org/iiif/manifest.json"}));
            reply.log.push(match got {
                Ok(v) => v["plan_id"].as_str().unwrap_or("?").to_string(),
                Err(e) => e,
            });
        }
        reply
    }
}

fn caller_manifest(id: &str) -> Manifest {
    Manifest::parse(&format!("id = \"{id}\"\nname = \"C\"\nversion = \"1\"\napi = 0\n[permissions]\nwrite = [\"import\"]\n")).unwrap()
}

#[test]
fn host_hands_the_importer_to_add_ons_loaded_before_and_after() {
    let (_d, s) = store();
    let mut host = AddonHost::new(s);
    host.add_builtin(caller_manifest("early"), Box::new(Caller)).unwrap();
    let ui = || ws_addon_sdk::Event::UiEvent { id: "go".into(), value: Value::Null };
    assert_eq!(host.dispatch("early", ui(), ctx("reader")).unwrap().log, ["import not available"]);

    host.set_importer(Arc::new(Stub::default()));
    host.add_builtin(caller_manifest("late"), Box::new(Caller)).unwrap();
    assert_eq!(host.dispatch("early", ui(), ctx("reader")).unwrap().log, ["plan-1"]);
    assert_eq!(host.dispatch("late", ui(), ctx("reader")).unwrap().log, ["plan-2"]);
}

#[test]
fn an_addon_holds_a_bounded_number_of_plans() {
    let stub = Arc::new(Stub::default());
    let (_d, mut a) = api("t", "write = [\"import\"]", Some(&stub));
    let first = a.call("import.preview", json!({"input": "https://example.org/m"})).unwrap()["plan_id"].clone();
    for _ in 0..20 {
        a.call("import.preview", json!({"input": "https://example.org/m"})).unwrap();
    }
    // The oldest was let go; the newest still starts.
    assert!(a.call("import.start", json!({"plan_id": first})).is_err());
    assert!(a.call("import.start", json!({"plan_id": "plan-21"})).is_ok());
}

//! `GET /api/features`, `GET /api/addons` and status routes of unconfigured features.
mod common;

use axum::http::{Method, StatusCode};
use common::*;
use serde_json::{json, Value};
use ws_api::{Config, LayersConfig};

/// Change the config of a fixture as if the server had started with it.
fn reconfigure(fx: &mut Fixture, f: impl FnOnce(&mut Config)) {
    let mut cfg = (*fx.state.cfg).clone();
    f(&mut cfg);
    fx.state = ws_api::AppState::new(fx.state.store.clone(), cfg, fx.state.bus.clone());
}

async fn features(fx: &Fixture) -> Value {
    let r = browser_get(fx, "/api/features").await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    r.json()
}

/// The views of every build; a build with optional modules reports more.
const VIEWS: [&str; 7] = ["lab", "findings", "chat", "filters", "counts", "import", "addons"];

fn assert_shape(f: &Value) {
    let views = f["views"].as_object().expect("views is an object");
    let mut keys: Vec<&str> = views.keys().map(String::as_str).collect();
    keys.sort();
    let mut want: Vec<&str> = ws_api::view_names().into_iter().chain(["import"]).collect();
    want.sort();
    assert_eq!(keys, want, "exactly the views of this build");
    assert!(VIEWS.iter().all(|v| views.contains_key(*v)), "the generic views are always reported");
    assert_eq!(views.len(), VIEWS.len(), "a generic build reports only the generic views");
    assert!(views.values().all(Value::is_boolean));
    assert_eq!(views["import"], true);
    assert!(f["chat_label"].is_null() || f["chat_label"].is_string());
    assert!(f["filters"].as_array().unwrap().iter().all(Value::is_string));
    assert!(matches!(f["mode"].as_str(), Some("local" | "proxy")));
    assert!(f["date_cutoff"].is_null() || f["date_cutoff"].is_i64());
    assert_eq!(f.as_object().unwrap().len(), 5, "views, chat_label, filters, mode, date_cutoff and nothing else");
}

#[tokio::test]
async fn a_bare_server_offers_only_what_it_can_serve() {
    let fx = Fixture::new();
    let f = features(&fx).await;
    assert_shape(&f);
    let v = &f["views"];
    for off in ["lab", "chat", "addons"] {
        assert_eq!(v[off], false, "{off} has nothing to show on a bare server");
    }
    // the built-in filters need no program, so a bare server has them
    for on in ["findings", "counts", "import", "filters"] {
        assert_eq!(v[on], true, "{on}");
    }
    assert_eq!((f["chat_label"].clone(), f["filters"].clone(), f["mode"].clone()), (Value::Null, json!([]), json!("proxy")));
    // Same contract on the agent listener.
    let r = get(fx.agent(), "/api/features", &[("Authorization", &fx.bearer())]).await;
    assert_eq!(r.json(), f);
    assert_unauthorized(&get(fx.browser(), "/api/features", &[]).await);
}

#[tokio::test]
async fn configured_features_and_view_overrides() {
    let mut fx = Fixture::new();
    reconfigure(&mut fx, |cfg| {
        cfg.assistant = Some(ws_api::AssistantConfig {
            command: vec!["true".into()],
            root: cfg.data_dir.clone(),
            workdir: None,
            sources: vec![],
            label: Some("Ask the archive".into()),
            author: None, ..Default::default() });
        cfg.layers = Some(LayersConfig {
            command: vec!["true".into()],
            builtin: true,
            workdir: None,
            cache_dir: None,
            max_concurrent: 1,
            timeout_s: 10,
            nice: 0,
            env: Default::default(),
            prerender: vec!["contrast".into(), "bad id!".into(), "inverted".into()],
            ..Default::default()
        });
        cfg.counts.fields.clear();
        cfg.views.set("lab", true);
        cfg.views.set("findings", false);
        // A view the config cannot serve stays off whatever the override says.
        cfg.views.set("counts", true);
    });
    let f = features(&fx).await;
    assert_shape(&f);
    let v = &f["views"];
    assert_eq!((v["chat"].clone(), v["filters"].clone()), (json!(true), json!(true)));
    assert_eq!((v["lab"].clone(), v["findings"].clone(), v["counts"].clone()), (json!(true), json!(false), json!(false)));
    assert_eq!(f["chat_label"], "Ask the archive");
    assert_eq!(f["filters"], json!(["contrast", "inverted"]), "only valid layer ids from the prerender list");
}

#[tokio::test]
async fn builtin_filters_can_be_turned_off() {
    let mut fx = Fixture::new();
    reconfigure(&mut fx, |cfg| cfg.layers = Some(LayersConfig { builtin: false, ..Default::default() }));
    let f = features(&fx).await;
    assert_eq!(f["views"]["filters"], false);
    // a command still turns them on whatever `builtin` says (the command wins)
    reconfigure(&mut fx, |cfg| cfg.layers = Some(LayersConfig { command: vec!["true".into()], builtin: false, ..Default::default() }));
    assert_eq!(features(&fx).await["views"]["filters"], true);
    // and [views] can hide the built-in set
    reconfigure(&mut fx, |cfg| {
        cfg.layers = None;
        cfg.views.set("filters", false);
    });
    assert_eq!(features(&fx).await["views"]["filters"], false);
}

#[tokio::test]
async fn data_turns_views_on() {
    let fx = Fixture::new();
    let put = send(fx.browser(), Method::PUT, &format!("/api/manuscripts/{MS}/symbols/basic"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"name": "Basic"}))).await;
    assert!(put.status.is_success(), "{:?}", String::from_utf8_lossy(&put.body));
    assert_eq!(features(&fx).await["views"]["lab"], true);
}

#[tokio::test]
async fn a_generic_build_has_no_other_views_or_routes() {
    let mut fx = Fixture::new();
    let names = ["fonts", "groups", "atlas", "label", "explore", "tests", "kb"];
    reconfigure(&mut fx, |cfg| names.iter().for_each(|v| cfg.views.set(v, true)));
    let v = features(&fx).await["views"].clone();
    for view in names {
        assert!(v.get(view).is_none(), "{view} is not in this build");
    }
    assert!(names.iter().all(|v| ws_api::unknown_keys(&format!("[views]\n{v} = true\n")) == [format!("views.{v}")]));
    for uri in [
        format!("/api/manuscripts/{MS}/atlas"),
        format!("/api/manuscripts/{MS}/glyph-groups"),
        format!("/api/manuscripts/{MS}/font-votes"),
        format!("/api/manuscripts/{MS}/tests"),
        format!("/api/manuscripts/{MS}/pages/{PAGE}/tests"),
        format!("/api/manuscripts/{MS}/explore/tasks"),
        format!("/api/manuscripts/{MS}/explore/trace-submissions"),
        "/api/kb/status".to_string(),
    ] {
        assert_eq!(browser_get(&fx, &uri).await.status, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn unconfigured_status_routes_say_disabled() {
    let fx = Fixture::new();
    for uri in ["/api/chat/status", "/api/chat/sources"] {
        let r = browser_get(&fx, uri).await;
        assert_eq!((r.status, r.json()), (StatusCode::OK, json!({"enabled": false})), "{uri}");
    }
}

fn write_addon(dir: &std::path::Path, id: &str, wasm: &[u8]) {
    let d = dir.join(id);
    std::fs::create_dir_all(&d).unwrap();
    let manifest = format!(
        "id = \"{id}\"\nname = \"Addon {id}\"\nversion = \"1.0.0\"\napi = 0\nentry = \"{id}.wasm\"\ndescription = \"test\"\n\
         [permissions]\nread = [\"pages\"]\nui = [\"panel\"]\n"
    );
    std::fs::write(d.join("addon.toml"), manifest).unwrap();
    std::fs::write(d.join(format!("{id}.wasm")), wasm).unwrap();
}

#[tokio::test]
async fn addons_are_listed_read_only() {
    let mut fx = Fixture::new();
    let config = fx.dir.path().join("workshop.toml");
    fx.state = fx.state.clone().with_config_path(config.clone());
    assert_eq!(browser_get(&fx, "/api/addons").await.json(), json!([]));
    let addons = fx.state.cfg.data_dir.join("addons");
    write_addon(&addons, "alpha", b"alpha-code");
    write_addon(&addons, "beta", b"beta-code");
    write_addon(&addons, "gamma", b"gamma-code");
    std::fs::create_dir_all(addons.join("broken")).unwrap();
    std::fs::write(addons.join("broken").join("addon.toml"), "not toml [").unwrap();
    // Approvals as `ws addon approve` writes them: alpha in full, beta only partly, gamma at an old hash.
    let mut ap = ws_addon::Approvals::default();
    let read = |id: &str| ws_addon::Candidate::read(&addons.join(id)).unwrap();
    let (a, b, g) = (read("alpha"), read("beta"), read("gamma"));
    ap.approve(&a.manifest, &a.sha256, None, 1).unwrap();
    ap.approve(&b.manifest, &b.sha256, Some(&["read:pages".to_string()]), 1).unwrap();
    ap.approve(&g.manifest, "0000", None, 1).unwrap();
    let approvals = ws_addon::approvals_path(&config);
    ap.save(&approvals).unwrap();
    let before = std::fs::read(&approvals).unwrap();

    let list = browser_get(&fx, "/api/addons").await.json();
    let by_id = |id: &str| list.as_array().unwrap().iter().find(|x| x["id"] == id).cloned().unwrap();
    assert_eq!(by_id("alpha")["status"], "approved");
    assert_eq!(by_id("alpha")["name"], "Addon alpha");
    assert_eq!(by_id("alpha")["version"], "1.0.0");
    let ids = |v: &Value| v.as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(ids(&by_id("alpha")["requested"]), ["read:pages", "ui:panel"]);
    assert_eq!(ids(&by_id("alpha")["granted"]), ["read:pages", "ui:panel"]);
    assert!(by_id("alpha")["requested"][0]["description"].as_str().unwrap().contains("pages"));
    assert_eq!((by_id("beta")["status"].clone(), ids(&by_id("beta")["granted"])), (json!("approved_partial"), vec!["read:pages".to_string()]));
    assert_eq!((by_id("gamma")["status"].clone(), by_id("gamma")["granted"].clone()), (json!("changed"), json!([])));
    assert_eq!(by_id("broken")["status"], "invalid");
    assert_eq!(features(&fx).await["views"]["addons"], true);

    // Nothing over HTTP can approve or change an approval.
    for (method, uri) in [
        (Method::POST, "/api/addons"),
        (Method::PUT, "/api/addons"),
        (Method::POST, "/api/addons/gamma/approve"),
        (Method::PUT, "/api/addons/gamma"),
        (Method::DELETE, "/api/addons/alpha"),
    ] {
        let r = send(fx.browser(), method.clone(), uri, &[(LOGIN_HEADER, LOGIN)], Some(json!({"permissions": ["read:pages"]}))).await;
        assert!(matches!(r.status, StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED), "{method} {uri}: {}", r.status);
    }
    assert_eq!(std::fs::read(&approvals).unwrap(), before, "approvals untouched");

    // A refused approvals file (group/other writable) approves nothing; the listing says so (no 500).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&approvals, std::fs::Permissions::from_mode(0o666)).unwrap();
        let r = browser_get(&fx, "/api/addons").await;
        assert_eq!(r.status, StatusCode::OK);
        let list = r.json();
        let alpha = list.as_array().unwrap().iter().find(|x| x["id"] == "alpha").cloned().unwrap();
        assert_eq!((alpha["status"].clone(), alpha["granted"].clone()), (json!("pending"), json!([])));
        assert!(alpha["error"].as_str().unwrap().contains("approvals.toml was refused"));
    }
}

#[tokio::test]
async fn date_cutoff_comes_from_the_config() {
    let mut fx = Fixture::new();
    assert_eq!(features(&fx).await["date_cutoff"], 1300);
    reconfigure(&mut fx, |cfg| cfg.date_cutoff = None);
    assert_eq!(features(&fx).await["date_cutoff"], Value::Null);
}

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

const ALL_VIEWS: [&str; 14] =
    ["lab", "fonts", "groups", "atlas", "label", "explore", "research", "tests", "chat", "kb", "filters", "counts", "import", "addons"];

fn assert_shape(f: &Value) {
    let views = f["views"].as_object().expect("views is an object");
    let mut keys: Vec<&str> = views.keys().map(String::as_str).collect();
    keys.sort();
    let mut want = ALL_VIEWS.to_vec();
    want.sort();
    assert_eq!(keys, want, "exactly the contracted views");
    assert!(views.values().all(Value::is_boolean));
    assert_eq!(views["import"], true);
    assert!(f["chat_label"].is_null() || f["chat_label"].is_string());
    assert!(f["filters"].as_array().unwrap().iter().all(Value::is_string));
    assert!(matches!(f["mode"].as_str(), Some("local" | "proxy")));
    assert_eq!(f.as_object().unwrap().len(), 4, "views, chat_label, filters, mode and nothing else");
}

#[tokio::test]
async fn a_bare_server_offers_only_what_it_can_serve() {
    let fx = Fixture::new();
    let f = features(&fx).await;
    assert_shape(&f);
    let v = &f["views"];
    for off in ["lab", "fonts", "groups", "atlas", "label", "explore", "chat", "kb", "filters", "addons"] {
        assert_eq!(v[off], false, "{off} has nothing to show on a bare server");
    }
    for on in ["research", "tests", "counts", "import"] {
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
            author: None,
        });
        cfg.kb = Some(ws_api::KbConfig { command: vec!["true".into()], workdir: cfg.data_dir.clone(), timeout_secs: 5, idea_timeout_secs: 5 });
        cfg.layers = Some(LayersConfig {
            command: vec!["true".into()],
            workdir: None,
            cache_dir: None,
            max_concurrent: 1,
            timeout_s: 10,
            nice: 0,
            env: Default::default(),
            prerender: vec!["contrast".into(), "bad id!".into(), "inverted".into()],
        });
        cfg.counts.fields.clear();
        cfg.views.lab = Some(true);
        cfg.views.research = Some(false);
        // A view the config cannot serve stays off whatever the override says.
        cfg.views.counts = Some(true);
    });
    let f = features(&fx).await;
    assert_shape(&f);
    let v = &f["views"];
    assert_eq!((v["chat"].clone(), v["kb"].clone(), v["filters"].clone()), (json!(true), json!(true), json!(true)));
    assert_eq!((v["lab"].clone(), v["research"].clone(), v["counts"].clone()), (json!(true), json!(false), json!(false)));
    assert_eq!(f["chat_label"], "Ask the archive");
    assert_eq!(f["filters"], json!(["contrast", "inverted"]), "only valid layer ids from the prerender list");
}

#[tokio::test]
async fn data_turns_views_on() {
    let fx = Fixture::new();
    let put = send(fx.browser(), Method::PUT, &format!("/api/manuscripts/{MS}/symbols/basic"), &[(LOGIN_HEADER, LOGIN)], Some(json!({"name": "Basic"}))).await;
    assert!(put.status.is_success(), "{:?}", String::from_utf8_lossy(&put.body));
    assert_eq!(features(&fx).await["views"]["lab"], true);
    let explore = json!({"text": "maybe"});
    let put = send(fx.browser(), Method::PUT, &format!("/api/manuscripts/{MS}/explore/ideas/i1"), &[(LOGIN_HEADER, LOGIN)], Some(explore)).await;
    assert!(put.status.is_success(), "{:?}", String::from_utf8_lossy(&put.body));
    assert_eq!(features(&fx).await["views"]["explore"], true);
}

#[cfg(not(feature = "research-extras"))]
#[tokio::test]
async fn without_research_extras_their_views_and_routes_are_gone() {
    let mut fx = Fixture::new();
    reconfigure(&mut fx, |cfg| {
        cfg.views.atlas = Some(true);
        cfg.views.fonts = Some(true);
        cfg.views.groups = Some(true);
        cfg.views.label = Some(true);
    });
    let v = features(&fx).await["views"].clone();
    for view in ["fonts", "groups", "atlas", "label"] {
        assert_eq!(v[view], false, "{view} is not in this build");
    }
    for uri in [format!("/api/manuscripts/{MS}/atlas"), format!("/api/manuscripts/{MS}/glyph-groups"), format!("/api/manuscripts/{MS}/font-votes")] {
        assert_eq!(browser_get(&fx, &uri).await.status, StatusCode::NOT_FOUND, "{uri}");
    }
}

#[tokio::test]
async fn unconfigured_status_routes_say_disabled() {
    let fx = Fixture::new();
    for uri in ["/api/kb/status", "/api/chat/status", "/api/chat/sources"] {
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
}

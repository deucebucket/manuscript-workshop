//! The add-on host functions `import.preview`, `import.start` and `discover.search`
//! served by the real importer hub.
mod common;

use common::import::*;
use common::*;
use serde_json::json;
use std::sync::Arc;
use ws_addon::{HostApi, Manifest};
use ws_api::addon_import::AddonImporter;
use ws_core::Author;

fn manifest(id: &str) -> Manifest {
    let text = format!("id = \"{id}\"\nname = \"X\"\nversion = \"1\"\napi = 0\n[permissions]\nread = [\"discover\"]\nwrite = [\"import\"]\n");
    Manifest::parse(&text).unwrap()
}

fn jpeg(seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(30, 20, |x, y| image::Rgb([(x * 3) as u8, (y * 9) as u8, seed]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

/// A local IIIF server: one manifest with two images. Returns its base URL.
fn serve_manifest() -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            tx.send(base.clone()).unwrap();
            let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ws-import/tests/fixtures/manifest_v3.json")).unwrap().replace("{BASE}", &base);
            use axum::routing::get;
            let app = axum::Router::new()
                .route("/v3/manifest", get(move || async move { ([("content-type", "application/json")], manifest) }))
                .route("/img/{n}", get(|axum::extract::Path(n): axum::extract::Path<String>| async move {
                    let seed: u8 = n.trim_end_matches(".jpg").parse().unwrap_or(0);
                    ([("content-type", "image/jpeg")], jpeg(seed))
                }));
            axum::serve(listener, app).await.unwrap();
        });
    });
    rx.recv().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn addon_previews_then_starts_its_own_plan_only() {
    let mut fx = Fixture::new();
    let mut ctx = fx.state.importer.ctx().clone();
    ctx.net = ws_library::net_policy::NetPolicy { allow_private: true };
    let discover = no_sources();
    let hub = ws_api::Importer::new(ctx, discover, inbox(&fx), ws_api::ImportLimits { max_upload: 1 << 20, max_files: 10, max_inbox: 1 << 24 }, fx.state.bus.clone());
    fx.state.importer = Arc::new(hub);
    let imp = Arc::new(AddonImporter::new(fx.state.importer.clone(), tokio::runtime::Handle::current()));
    let base = serve_manifest();

    let (state, imp2) = (fx.state.clone(), imp.clone());
    let out = tokio::task::spawn_blocking(move || {
        let fx_store = state.store.clone();
        let m = manifest("one");
        let mut a = HostApi::new(fx_store.clone(), &m, m.granted(), json!({}));
        a.set_importer(Some(imp2.clone()));
        a.set_ctx(ws_addon::Ctx { manuscript: MS.into(), page: PAGE.into(), user: Some(Author::User("alice".into())) });
        let mut b = HostApi::new(fx_store, &manifest("two"), manifest("two").granted(), json!({}));
        b.set_importer(Some(imp2));

        // A path on this machine is not a link.
        assert!(a.call("import.preview", json!({"input": "/etc"})).is_err());
        let p = a.call("import.preview", json!({"input": format!("{base}/v3/manifest")})).unwrap();
        let plan_id = p["plan_id"].as_str().unwrap().to_string();
        assert_eq!(p["plan"]["kind"], "iiif_manifest");
        // Another add-on cannot start it; neither can one that never previewed it.
        assert!(b.call("import.start", json!({"plan_id": plan_id})).unwrap_err().contains("no such plan"));
        assert!(a.call("import.start", json!({"plan_id": "0123456789abcdef0123456789abcdef"})).unwrap_err().contains("no such plan"));
        let job = a.call("import.start", json!({"plan_id": plan_id, "edits": {"title": "From an add-on"}})).unwrap();
        // Spent after use.
        assert!(a.call("import.start", json!({"plan_id": plan_id})).is_err());
        job["job"]["id"].as_u64().unwrap()
    })
    .await
    .unwrap();

    let job = wait_job(&fx, out).await;
    assert_eq!(job["state"], "done", "{job}");
    assert!(fx.state.store.list_manuscripts().unwrap().iter().any(|m| m.title == "From an add-on"));
    let note = fx.state.store.events_since(0, 1000).unwrap().into_iter().find(|e| e.kind == "import.requested").unwrap();
    assert_eq!(note.author.to_string(), "agent:addon-one");
    assert_eq!(note.payload["on_behalf_of"], "alice");
    // The job is visible to the person it ran for, not to an unrelated agent token.
    assert_eq!(agent_json(&fx, axum::http::Method::GET, &format!("/api/import/jobs/{out}"), None).await.status, axum::http::StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn discover_search_and_missing_importer() {
    let fx = Fixture::new();
    let imp = Arc::new(AddonImporter::new(fx.state.importer.clone(), tokio::runtime::Handle::current()));
    let m = manifest("t");
    let store = fx.state.store.clone();
    tokio::task::spawn_blocking(move || {
        let mut with = HostApi::new(store.clone(), &m, m.granted(), json!({}));
        with.set_importer(Some(imp));
        // No source is configured in the fixture, so the answer is an empty list, not an error.
        let r = with.call("discover.search", json!({"q": "herbal"})).unwrap();
        assert_eq!(r["sources"], json!([]));
        assert!(with.call("discover.search", json!({})).is_err());
        // Without a handle the functions say so (after the permission check).
        let mut none = HostApi::new(store, &m, m.granted(), json!({}));
        for f in ["import.preview", "import.start", "discover.search"] {
            let e = none.call(f, json!({"input": "https://example.org/m", "plan_id": "x", "q": "a"})).unwrap_err();
            assert_eq!(e, "import not available", "{f}");
        }
    })
    .await
    .unwrap();
}

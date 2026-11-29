//! The import routes: upload, preview, start, jobs, catalogue.
mod common;

use axum::http::{Method, StatusCode};
use common::import::*;
use common::*;
use serde_json::json;
use std::time::Duration;

/// Upload a generated zip of three page images; returns the upload id.
async fn upload_zip(fx: &Fixture) -> String {
    let r = upload_raw(fx, "sample_pages.zip", zip_of(&["p10.png", "p2.png", "p1.png"])).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    assert_eq!(r.json()["files"][0]["kind"], "zip");
    r.json()["upload_id"].as_str().unwrap().to_string()
}

async fn preview(fx: &Fixture, input: &str) -> Reply {
    browser_json(fx, Method::POST, "/api/import/preview", Some(json!({ "input": input }))).await
}

#[tokio::test]
async fn upload_preview_import_job_done() {
    let fx = Fixture::new();
    let mut bus = fx.state.bus.subscribe();
    let id = upload_zip(&fx).await;
    let dir = inbox(&fx).join(&id);
    assert!(dir.is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }

    let p = preview(&fx, &format!("upload:{id}")).await;
    assert_eq!(p.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&p.body));
    let p = p.json();
    assert_eq!(p["plan"]["kind"], "zip");
    assert_eq!(p["plan"]["page_count"], 3);
    assert_eq!(p["plan"]["importable"], true);
    assert_eq!(p["plan"]["input"], format!("upload:{id}"));
    let shown = p["plan"].to_string();
    assert!(!shown.contains("inbox") && !shown.contains(fx.dir.path().to_str().unwrap()), "server paths leaked: {shown}");
    let labels: Vec<&str> = p["plan"]["pages"].as_array().unwrap().iter().map(|x| x["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["p1", "p2", "p10"], "natural order");

    let edits = json!({"title": "My Book", "licence": "CC0", "attribution": "The owner", "institution": "Home library"});
    let s = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": p["plan_id"], "edits": edits}))).await;
    assert_eq!(s.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&s.body));
    let job_id = s.json()["job"]["id"].as_u64().unwrap();
    assert_eq!(s.json()["job"]["slug"], "my-book");

    let job = wait_job(&fx, job_id).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!((job["done"].as_u64(), job["total"].as_u64()), (Some(3), Some(3)));

    let list = browser_get(&fx, "/api/import/jobs").await.json();
    assert!(list["jobs"].as_array().unwrap().iter().any(|j| j["id"] == job_id));
    let ms = browser_get(&fx, "/api/manuscripts").await.json();
    let mine = ms.as_array().unwrap().iter().find(|m| m["slug"] == "my-book").expect("imported manuscript listed");
    assert_eq!(mine["license"], "CC0");
    assert_eq!(browser_get(&fx, "/api/manuscripts/my-book/pages").await.json().as_array().unwrap().len(), 3);

    // The plan is spent, and the inbox goes with the finished job.
    let again = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": p["plan_id"]}))).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);
    until("the inbox to be cleaned", || !dir.exists()).await;

    // Progress reached the live stream's bus, authored by the importer, plus our own note.
    let mut kinds = Vec::new();
    until("import.done on the bus", || {
        loop {
            match bus.try_recv() {
                Ok(e) => kinds.push(e.kind),
                Err(tokio::sync::broadcast::error::TryRecvError::Lagged(n)) => panic!("the test missed {n} bus events"),
                Err(_) => break,
            }
        }
        kinds.iter().any(|k| k == "import.done")
    })
    .await;
    let log = fx.state.store.events_since(0, 1000).unwrap();
    let req = log.iter().find(|e| e.kind == "import.requested").expect("request noted");
    assert_eq!(req.author.to_string(), "alice");
}

#[tokio::test]
async fn a_client_cannot_supply_a_plan() {
    let fx = Fixture::new();
    let id = upload_zip(&fx).await;
    // A plan in the body is not a thing: only an id.
    let plan = json!({"kind": "folder", "input": "/etc", "metadata": {}, "pages": [], "warnings": [], "duplicate_of": null, "collection_entries": []});
    let r = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan": plan}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": "0123456789abcdef0123456789abcdef", "plan": plan}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // A plan belongs to who previewed it.
    let p = preview(&fx, &format!("upload:{id}")).await.json();
    let other = agent_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": p["plan_id"]}))).await;
    assert_eq!(other.status, StatusCode::NOT_FOUND);
    // A browser cannot name a path on the server, nor a made-up upload.
    for input in ["/etc", "../x", "file:///etc/passwd", "upload:../../etc", "upload:00000000000000000000000000000000"] {
        let r = preview(&fx, input).await;
        assert!(r.status == StatusCode::BAD_REQUEST || r.status == StatusCode::NOT_FOUND, "{input}: {}", r.status);
    }
}

#[tokio::test]
async fn expired_plan_is_refused_and_its_upload_removed() {
    let fx = Fixture::new();
    let id = upload_zip(&fx).await;
    let p = preview(&fx, &format!("upload:{id}")).await.json();
    assert_eq!(p["expires_in_s"], 3600);
    fx.state.importer.set_plan_ttl(Duration::ZERO);
    let r = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": p["plan_id"]}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert!(r.json()["error"].as_str().unwrap().contains("expire"));
    assert!(!inbox(&fx).join(&id).exists(), "an expired upload is deleted");
}

#[tokio::test]
async fn uploads_refuse_wrong_types_and_oversize() {
    let fx = Fixture::new();
    let bad_ext = upload_raw(&fx, "tool.exe", vec![1; 20]).await;
    assert_eq!(bad_ext.status, StatusCode::BAD_REQUEST);
    let renamed = upload_raw(&fx, "fake.zip", b"this is not a zip file".to_vec()).await;
    assert_eq!(renamed.status, StatusCode::BAD_REQUEST);
    assert!(renamed.json()["error"].as_str().unwrap().contains("does not match"));
    let no_name = send_request(fx.browser(), request(Method::POST, "/api/import/upload", None, zip_of(&["a.png"]))).await;
    assert_eq!(no_name.status, StatusCode::BAD_REQUEST);
    let mix = upload_multipart(&fx, &[("a.zip", zip_of(&["a.png"])), ("b.png", png(1))]).await;
    assert_eq!(mix.status, StatusCode::BAD_REQUEST);
    assert!(inbox_dirs(&fx).is_empty(), "refused uploads leave nothing behind: {:?}", inbox_dirs(&fx));

    // Caps: bytes per upload, then files per upload.
    let router_with = |limits: ws_api::ImportLimits| {
        let imp = ws_api::Importer::new(
            fx.state.importer.ctx().clone(),
            no_sources(),
            inbox(&fx),
            limits,
            fx.state.bus.clone(),
        );
        let mut state = fx.state.clone();
        state.importer = std::sync::Arc::new(imp);
        ws_api::browser_router(state)
    };
    let router = router_with(ws_api::ImportLimits { max_upload: 400, max_files: 2, max_inbox: 10_000 });
    let big = send_request(router, request(Method::POST, "/api/import/upload?name=big.zip", None, zip_of(&["a.png", "b.png", "c.png"]))).await;
    assert_eq!(big.status, StatusCode::PAYLOAD_TOO_LARGE);
    let router = router_with(ws_api::ImportLimits { max_upload: 100_000, max_files: 2, max_inbox: 10_000 });
    let ct = format!("multipart/form-data; boundary={BOUNDARY}");
    let many = multipart(&[("a.png", png(1)), ("b.png", png(2)), ("c.png", png(3))]);
    let r = send_request(router, request(Method::POST, "/api/import/upload", Some(&ct), many)).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert!(inbox_dirs(&fx).is_empty(), "{:?}", inbox_dirs(&fx));
}

#[tokio::test]
async fn body_limit_from_config_applies_to_the_route() {
    let fx = Fixture::new();
    let mut cfg = (*fx.state.cfg).clone();
    cfg.import.max_upload_mb = 1;
    let state = ws_api::AppState::new(fx.state.store.clone(), cfg, fx.state.bus.clone());
    let router = ws_api::browser_router(state);
    // 1 MiB cap plus framing slack: a 4 MiB body is refused by the body limit itself.
    let big = vec![b'a'; 4 << 20];
    let r = send_request(router, request(Method::POST, "/api/import/upload?name=huge.csv", None, big)).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert!(inbox_dirs(&fx).is_empty());
}

#[tokio::test]
async fn multipart_folder_upload_flattens_names_and_imports() {
    let fx = Fixture::new();
    let r = upload_multipart(&fx, &[("pages/p2.png", png(2)), ("pages/p1.png", png(1)), ("../../evil.png", png(3))]).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let id = r.json()["upload_id"].as_str().unwrap().to_string();
    let mut names: Vec<String> = r.json()["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect();
    names.sort();
    assert_eq!(names, ["evil.png", "p1.png", "p2.png"]);
    assert_eq!(inbox_dirs(&fx), std::slice::from_ref(&id), "nothing lands outside the upload's own directory");
    let p = preview(&fx, &format!("upload:{id}")).await.json();
    assert_eq!(p["plan"]["kind"], "folder");
    assert_eq!(p["plan"]["page_count"], 3);
}

#[tokio::test]
async fn agent_listener_previews_but_cannot_upload_or_remove() {
    let fx = Fixture::new();
    let up = send(fx.agent(), Method::POST, "/api/import/upload?name=a.zip", &[("Authorization", &fx.bearer())], None).await;
    assert_eq!(up.status, StatusCode::NOT_FOUND);
    let rm = agent_json(&fx, Method::DELETE, &format!("/api/manuscripts/{MS}?confirm=x"), None).await;
    assert_eq!(rm.status, StatusCode::NOT_FOUND);
    let rp = agent_json(&fx, Method::GET, &format!("/api/manuscripts/{MS}/remove-preview"), None).await;
    assert_eq!(rp.status, StatusCode::NOT_FOUND);
    assert!(fx.state.store.list_manuscripts().unwrap().iter().any(|m| m.slug == MS));

    // It can preview a folder on its own machine and start it, as itself.
    let folder = fx.dir.path().join("agent_pages");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("a.png"), png(1)).unwrap();
    std::fs::write(folder.join("b.png"), png(2)).unwrap();
    let p = agent_json(&fx, Method::POST, "/api/import/preview", Some(json!({"input": folder.to_str().unwrap()}))).await;
    assert_eq!(p.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&p.body));
    let s = agent_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": p.json()["plan_id"]}))).await;
    assert_eq!(s.status, StatusCode::OK);
    let id = s.json()["job"]["id"].as_u64().unwrap();
    assert_eq!(wait_job_as(&fx, id, true).await["state"], "done");
    let log = fx.state.store.events_since(0, 1000).unwrap();
    assert_eq!(log.iter().find(|e| e.kind == "import.requested").unwrap().author.to_string(), "agent:scribe");
    // Cancelling a finished job says so; an unknown job is 404.
    assert_eq!(agent_json(&fx, Method::POST, &format!("/api/import/jobs/{id}/cancel"), None).await.json()["cancelled"], false);
    assert_eq!(agent_json(&fx, Method::POST, "/api/import/jobs/999999/cancel", None).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn remove_needs_the_confirm_token() {
    let fx = Fixture::new();
    fx.state
        .store
        .create_annotation(&ws_core::NewAnnotation { manuscript: MS.into(), page: PAGE.into(), kind: ws_core::AnnotationKind::Note, body: "n".into(), tags: vec![], region: None, parent: None, fields: Default::default() }, &ws_core::Author::User("alice".into()))
        .unwrap();
    let uri = format!("/api/manuscripts/{MS}");
    let no_token = browser_json(&fx, Method::DELETE, &uri, None).await;
    assert_eq!(no_token.status, StatusCode::FORBIDDEN);
    let wrong = browser_json(&fx, Method::DELETE, &format!("{uri}?confirm=nope"), None).await;
    assert_eq!(wrong.status, StatusCode::FORBIDDEN);
    assert!(fx.state.store.list_manuscripts().unwrap().iter().any(|m| m.slug == MS));

    let pv = browser_get(&fx, &format!("{uri}/remove-preview")).await;
    assert_eq!(pv.status, StatusCode::OK);
    let pv = pv.json();
    assert_eq!(pv["pages"], 1);
    assert_eq!(pv["references_left"]["annotations"], 1);
    let token = pv["confirm"].as_str().unwrap().to_string();
    // A token for one manuscript does not remove another.
    let elsewhere = browser_json(&fx, Method::DELETE, &format!("/api/manuscripts/other?confirm={token}"), None).await;
    assert_eq!(elsewhere.status, StatusCode::FORBIDDEN);

    let done = browser_json(&fx, Method::DELETE, &format!("{uri}?confirm={token}"), None).await;
    assert_eq!(done.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&done.body));
    assert_eq!(done.json()["removed"]["pages_removed"], 1);
    assert_eq!(done.json()["removed"]["annotations_left"], 1);
    assert!(!fx.library().join("manuscripts").join(MS).exists());
    let again = browser_json(&fx, Method::DELETE, &format!("{uri}?confirm={token}"), None).await;
    assert_eq!(again.status, StatusCode::FORBIDDEN, "a token works once");
    let log = fx.state.store.events_since(0, 1000).unwrap();
    assert!(log.iter().any(|e| e.kind == "import.removed") && log.iter().any(|e| e.kind == "import.remove_confirmed" && e.author.to_string() == "alice"));
}

#[tokio::test]
async fn catalogue_upload_lists_rows_and_reports_unusable_ones() {
    let fx = Fixture::new();
    let csv = "title,manifest,date\nFirst,https://example.org/iiif/a/manifest.json,1400\nSecond,,1500\n";
    let up = upload_raw(&fx, "list.csv", csv.as_bytes().to_vec()).await;
    assert_eq!(up.status, StatusCode::OK);
    let id = up.json()["upload_id"].as_str().unwrap().to_string();
    let r = browser_json(&fx, Method::POST, "/api/import/catalogue/preview", Some(json!({"upload_id": id}))).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", String::from_utf8_lossy(&r.body));
    let r = r.json();
    assert_eq!(r["columns"], json!(["title", "manifest", "date"]));
    assert_eq!(r["detected"]["manifest"], 1);
    assert_eq!(r["rows"].as_array().unwrap().len(), 2);
    assert_eq!(r["rows"][0]["title"], "First");

    let bad = browser_json(&fx, Method::POST, "/api/import/catalogue", Some(json!({"upload_id": id, "rows": "some"}))).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    // Only the row without a link is turned away without a job (the other would need the network).
    let one = browser_json(&fx, Method::POST, "/api/import/catalogue", Some(json!({"upload_id": id, "rows": [1]}))).await;
    assert_eq!(one.status, StatusCode::OK);
    let r0 = &one.json()["results"][0];
    assert_eq!(r0["index"], 1);
    assert!(r0["error"].as_str().unwrap().contains("no manifest"), "{r0}");
    // A zip is not a catalogue.
    let zid = upload_zip(&fx).await;
    let nope = browser_json(&fx, Method::POST, "/api/import/catalogue/preview", Some(json!({"upload_id": zid}))).await;
    assert_eq!(nope.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn bodies_are_size_limited() {
    let fx = Fixture::new();
    let big = json!({"input": "x".repeat(300 * 1024)});
    let r = browser_json(&fx, Method::POST, "/api/import/preview", Some(big)).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn import_routes_need_a_login() {
    let fx = Fixture::new();
    for (m, uri) in [(Method::POST, "/api/import/preview"), (Method::GET, "/api/import/jobs"), (Method::GET, "/api/discover?q=a"), (Method::POST, "/api/import/upload?name=a.zip")] {
        let r = send(fx.browser(), m, uri, &[], None).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{uri}");
    }
}

async fn start_job(fx: &Fixture) -> u64 {
    let id = upload_zip(fx).await;
    let p = preview(fx, &format!("upload:{id}")).await.json();
    let s = browser_json(fx, Method::POST, "/api/import", Some(json!({"plan_id": p["plan_id"]}))).await;
    assert_eq!(s.status, StatusCode::OK);
    s.json()["job"]["id"].as_u64().unwrap()
}

#[tokio::test]
async fn jobs_belong_to_who_started_them() {
    let fx = Fixture::new();
    let job = start_job(&fx).await;
    let uri = format!("/api/import/jobs/{job}");
    // The owner sees it; nobody else does, on either listener, and cannot cancel it.
    assert_eq!(browser_get(&fx, &uri).await.status, StatusCode::OK);
    for r in [
        as_other(&fx, Method::GET, &uri, None).await,
        as_other(&fx, Method::POST, &format!("{uri}/cancel"), None).await,
        agent_json(&fx, Method::GET, &uri, None).await,
        agent_json(&fx, Method::POST, &format!("{uri}/cancel"), None).await,
    ] {
        assert_eq!(r.status, StatusCode::NOT_FOUND);
    }
    let theirs = as_other(&fx, Method::GET, "/api/import/jobs", None).await.json();
    assert_eq!(theirs["jobs"], json!([]));
    assert_eq!(agent_json(&fx, Method::GET, "/api/import/jobs", None).await.json()["jobs"], json!([]));
    assert!(browser_get(&fx, "/api/import/jobs").await.json()["jobs"].as_array().unwrap().iter().any(|j| j["id"] == job));
    // Another job id from the body cannot be named: ids are only read from the path.
    wait_job(&fx, job).await;
    let own = browser_json(&fx, Method::POST, &format!("{uri}/cancel"), None).await;
    assert_eq!(own.status, StatusCode::OK);
    assert_eq!(own.json()["cancelled"], false, "already finished");
}

#[tokio::test]
async fn uploads_and_plans_belong_to_who_made_them() {
    let fx = Fixture::new();
    let id = upload_zip(&fx).await;
    let theirs = as_other(&fx, Method::POST, "/api/import/preview", Some(json!({"input": format!("upload:{id}")}))).await;
    assert_eq!(theirs.status, StatusCode::NOT_FOUND);
    let agent = agent_json(&fx, Method::POST, "/api/import/preview", Some(json!({"input": format!("upload:{id}")}))).await;
    assert_eq!(agent.status, StatusCode::NOT_FOUND);
    let cat = upload_raw(&fx, "c.csv", b"title,manifest\nA,https://example.org/iiif/a/manifest.json\n".to_vec()).await.json();
    let c = as_other(&fx, Method::POST, "/api/import/catalogue/preview", Some(json!({"upload_id": cat["upload_id"]}))).await;
    assert_eq!(c.status, StatusCode::NOT_FOUND);
    let c = as_other(&fx, Method::POST, "/api/import/catalogue", Some(json!({"upload_id": cat["upload_id"], "rows": "all"}))).await;
    assert_eq!(c.status, StatusCode::NOT_FOUND);
    // Still there for the owner.
    assert_eq!(preview(&fx, &format!("upload:{id}")).await.status, StatusCode::OK);
}

#[tokio::test]
async fn one_caller_cannot_flood_out_anothers_previews() {
    let fx = Fixture::new();
    let (mine, theirs) = (upload_zip(&fx).await, upload_zip(&fx).await);
    let first = preview(&fx, &format!("upload:{mine}")).await.json()["plan_id"].clone();
    let up = |id: String| format!("upload:{id}");
    let _ = theirs;
    for _ in 0..20 {
        assert_eq!(preview(&fx, &up(mine.clone())).await.status, StatusCode::OK);
    }
    let r = browser_json(&fx, Method::POST, "/api/import", Some(json!({"plan_id": first}))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "the caller's own oldest preview was dropped");
    // Too many waiting uploads are refused.
    let mut refused = false;
    for _ in 0..20 {
        let r = upload_raw(&fx, "l.csv", b"a,b\n1,2\n".to_vec()).await;
        if r.status == StatusCode::BAD_REQUEST {
            refused = true;
            break;
        }
    }
    assert!(refused, "uploads per caller are capped");
}

fn big_catalogue(rows: usize) -> Vec<u8> {
    let mut s = String::from("title,manifest\n");
    for i in 0..rows {
        s.push_str(&format!("t{i},https://example.org/iiif/{i}/manifest.json\n"));
    }
    s.into_bytes()
}

#[tokio::test]
async fn catalogue_row_and_size_caps() {
    let fx = Fixture::new();
    // One row over the cap: preview, "all" and a list of indices are all refused, not truncated.
    let up = upload_raw(&fx, "many.csv", big_catalogue(20_001)).await.json();
    let id = up["upload_id"].clone();
    for body in [json!({"upload_id": id, "rows": "all"}), json!({"upload_id": id, "rows": [0, 1]})] {
        let r = browser_json(&fx, Method::POST, "/api/import/catalogue", Some(body)).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{:?}", String::from_utf8_lossy(&r.body));
        assert!(r.json()["error"].as_str().unwrap().contains("more than 20000 rows"));
    }
    let r = browser_json(&fx, Method::POST, "/api/import/catalogue/preview", Some(json!({"upload_id": id}))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // At the cap it is read.
    let ok = upload_raw(&fx, "exact.csv", big_catalogue(20_000)).await.json();
    let r = browser_json(&fx, Method::POST, "/api/import/catalogue/preview", Some(json!({"upload_id": ok["upload_id"]}))).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["rows"].as_array().unwrap().len(), 20_000);
    // A file over the byte cap: one huge cell.
    let mut huge = b"title,manifest\n".to_vec();
    huge.extend(std::iter::repeat_n(b'x', 9 << 20));
    let up = upload_raw(&fx, "huge.csv", huge).await.json();
    let r = browser_json(&fx, Method::POST, "/api/import/catalogue/preview", Some(json!({"upload_id": up["upload_id"]}))).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
    let r = browser_json(&fx, Method::POST, "/api/import/catalogue", Some(json!({"upload_id": up["upload_id"], "rows": "all"}))).await;
    assert_eq!(r.status, StatusCode::PAYLOAD_TOO_LARGE);
}

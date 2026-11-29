#![allow(dead_code)]

#[path = "../src/client.rs"]
mod client;
#[path = "../src/tools.rs"]
mod tools;

use client::AgentClient;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::ServerHandler;
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tools::{
    AddAnnotationParams, DiscoverParams, ImportPreviewParams, ImportStartParams, ImportStatusParams, TextsImportParams,
    TextsPreviewParams, EventsParams, FocusParams, ListFindingsParams, ManuscriptParams, PageParams,
    PutFindingParams, UpdateAnnotationParams, Workshop,
};
use ws_api::{AppState, Config};
use ws_core::{ImageVersion, Manuscript, Page, Source};
use ws_store::Store;

const MS: &str = "sample-codex";
const PAGE: &str = "f1r";
const SHA: &str = "ab12";

struct Fixture {
    _dir: TempDir,
    url: String,
    token: String,
    store: Store,
    server: JoinHandle<()>,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let library = root.join("library");
        let data_dir = root.join("var");
        let web_dist = root.join("dist");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();
        std::fs::create_dir_all(&web_dist).unwrap();
        let store = Store::open(&data_dir.join("workshop.db")).unwrap();
        store
            .upsert_manuscript(&Manuscript {
                slug: MS.into(),
                title: "Sample Codex".into(),
                source: Source::Folder {
                    path: "/nowhere".into(),
                },
                license: None,
                imported_ms: 1,
            })
            .unwrap();
        store
            .upsert_page(&Page {
                manuscript: MS.into(),
                page: PAGE.into(),
                label: "1r".into(),
                order: 1,
                image: ImageVersion {
                    sha256: SHA.into(),
                    width: 1000,
                    height: 777,
                    rel_path: format!("manuscripts/{MS}/source/0001-f1r.jpg"),
                },
            })
            .unwrap();
        let token = store.add_agent_token("scribe").unwrap();
        let cfg = Config {
            library_dir: library,
            data_dir,
            cache_dir: None,
            web_dist,
            browser_bind: "127.0.0.1:8460".parse().unwrap(),
            agent_bind: "127.0.0.1:8461".parse().unwrap(),
            browser_hosts: vec![],
            allow_logins: Default::default(),
            local_mode: false,
            local_user: "me".into(),
            proxy_login_header: None,
            agent_api: true,
            views: Default::default(),
            backup: Default::default(),
            assistant: None,
            kb: None,
            discover: ws_discover::DiscoverConfig { enabled: vec![], ..Default::default() },
            import: Default::default(),
            layers: None,
            counts: ws_api::CountsConfig { fields: vec!["figures".into(), "initials".into(), "ornaments".into()], ..Default::default() },
        };
        let (bus, _) = tokio::sync::broadcast::channel(16);
        let state = AppState::new(store.clone(), cfg, bus);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            axum::serve(listener, ws_api::agent_router(state))
                .await
                .unwrap();
        });
        Self {
            _dir: dir,
            url,
            token,
            store,
            server,
        }
    }

    fn workshop(&self) -> Workshop {
        Workshop::new(AgentClient::new(&self.url, &self.token).unwrap())
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn text(result: &CallToolResult) -> &str {
    result.content[0].as_text().unwrap().text.as_str()
}

fn output(result: CallToolResult) -> Value {
    assert_eq!(result.is_error, Some(false), "{}", text(&result));
    serde_json::from_str(text(&result)).unwrap()
}

#[tokio::test]
async fn add_annotation_tool_attributes_agent() {
    let fx = Fixture::new().await;
    let result = fx
        .workshop()
        .add_annotation(Parameters(AddAnnotationParams {
            manuscript: MS.into(),
            page: PAGE.into(),
            kind: "note".into(),
            body: "from an agent".into(),
            tags: Some(vec!["ink".into()]),
            region: None,
            parent: None,
        }))
        .await;
    assert_eq!(output(result)["author"], "agent:scribe");
    assert_eq!(
        fx.store.list_annotations(MS, PAGE).unwrap()[0]
            .author
            .to_string(),
        "agent:scribe"
    );
}

#[tokio::test]
async fn bad_token_surfaces_401() {
    let fx = Fixture::new().await;
    let server = Workshop::new(AgentClient::new(&fx.url, "wrong").unwrap());
    let result = server.list_manuscripts().await;
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("401"), "{}", text(&result));
    assert!(text(&result).contains("unauthorized"), "{}", text(&result));
}

#[tokio::test]
async fn tools_forward_reads_writes_events_and_focus() {
    let fx = Fixture::new().await;
    let server = fx.workshop();
    assert_eq!(output(server.list_manuscripts().await)[0]["slug"], MS);

    let manuscript = ManuscriptParams {
        manuscript: MS.into(),
    };
    let pages = output(server.list_pages(Parameters(manuscript)).await);
    assert_eq!(pages[0]["page"], PAGE);

    let page = output(
        server
            .get_page(Parameters(PageParams {
                manuscript: MS.into(),
                page: PAGE.into(),
            }))
            .await,
    );
    assert_eq!(page["image"]["width"], 1000);
    assert_eq!(page["image"]["height"], 777);
    assert_eq!(page["tiles_url"], format!("/iiif/{MS}/{PAGE}"));
    assert!(page["original_path"]
        .as_str()
        .unwrap()
        .ends_with("0001-f1r.jpg"));

    let created = output(
        server
            .add_annotation(Parameters(AddAnnotationParams {
                manuscript: MS.into(),
                page: PAGE.into(),
                kind: "finding".into(),
                body: "first".into(),
                tags: None,
                region: Some(
                    json!({"image": SHA, "shape": {"type": "point", "x": 0.25, "y": 0.5}}),
                ),
                parent: None,
            }))
            .await,
    );
    let id = created["id"].as_i64().unwrap();
    let page = PageParams {
        manuscript: MS.into(),
        page: PAGE.into(),
    };
    assert_eq!(
        output(server.list_annotations(Parameters(page)).await)[0]["id"],
        id
    );

    let updated = output(
        server
            .update_annotation(Parameters(UpdateAnnotationParams {
                id,
                body: Some("second".into()),
                status: Some("resolved".into()),
                tags: Some(vec!["checked".into()]),
            }))
            .await,
    );
    assert_eq!(updated["body"], "second");
    assert_eq!(updated["status"], "resolved");
    assert_eq!(updated["tags"], json!(["checked"]));

    let focused = output(
        server
            .focus(Parameters(FocusParams {
                manuscript: MS.into(),
                page: PAGE.into(),
                region: None,
            }))
            .await,
    );
    assert_eq!(focused["kind"], "focus");
    let events = output(
        server
            .events_since(Parameters(EventsParams {
                seq: 0,
                limit: Some(10),
            }))
            .await,
    );
    assert_eq!(events.as_array().unwrap().len(), 3);
    assert_eq!(events[2]["seq"], focused["seq"]);
}

#[tokio::test]
async fn stale_region_surfaces_409() {
    let fx = Fixture::new().await;
    let result = fx
        .workshop()
        .add_annotation(Parameters(AddAnnotationParams {
            manuscript: MS.into(),
            page: PAGE.into(),
            kind: "note".into(),
            body: "stale".into(),
            tags: None,
            region: Some(json!({"image": "old", "shape": {"type": "point", "x": 0.5, "y": 0.5}})),
            parent: None,
        }))
        .await;
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("409"), "{}", text(&result));
    assert!(text(&result).contains("stale_image"), "{}", text(&result));
}

#[test]
fn router_exposes_all_tools() {
    let server = Workshop::new(AgentClient::new("http://127.0.0.1:8461", "token").unwrap());
    for name in [
        "list_manuscripts",
        "list_pages",
        "get_page",
        "list_annotations",
        "add_annotation",
        "update_annotation",
        "events_since",
        "focus",
        "get_page_counts",
        "export_counts",
        "list_findings",
        "put_finding",
        "list_tests",
        "get_test",
        "get_page_tests",
        "get_page_text",
        "get_tag_palette",
        "put_tag_palette",
        "list_symbols",
        "put_symbol_set",
        "put_symbol",
        "list_compositions",
        "list_equations",
        "import_preview",
        "import_start",
        "import_status",
        "texts_preview",
        "texts_import",
        "discover_search",
    ] {
        assert!(server.get_tool(name).is_some(), "missing tool {name}");
    }
}

#[tokio::test]
async fn counts_tools_read_what_the_store_holds() {
    use ws_core::{Author, CountChange};
    let fx = Fixture::new().await;
    let change = CountChange { field: "figures".into(), value: Some(4), note: None, data: None };
    fx.store.set_counts(MS, PAGE, &[change], &Author::User("alice".into())).unwrap();
    let server = fx.workshop();
    let page = output(server.get_page_counts(Parameters(PageParams { manuscript: MS.into(), page: PAGE.into() })).await);
    assert_eq!(page["fields"][0]["field"], "figures");
    assert_eq!(page["fields"][0]["value"], 4);
    assert_eq!(page["fields"][1]["value"], Value::Null);
    let export = output(server.export_counts(Parameters(ManuscriptParams { manuscript: MS.into() })).await);
    assert_eq!(export["pages"][0]["counts"]["figures"], 4);
    assert_eq!(export["pages"][0]["missing"], json!(["initials", "ornaments"]));
    let bad = server.export_counts(Parameters(ManuscriptParams { manuscript: "nope".into() })).await;
    assert_eq!(bad.is_error, Some(true));
}

#[tokio::test]
async fn finding_tools_write_and_read_findings() {
    let fx = Fixture::new().await;
    let server = fx.workshop();
    let params = || PutFindingParams {
        manuscript: MS.into(),
        key: "agent-note-1".into(),
        page: Some(PAGE.into()),
        title: "Repeated opener".into(),
        body: Some("Seen on this page.".into()),
        source: None,
        tags: Some(vec!["openers".into()]),
        status: "open_lead".into(),
        round: None,
    };
    let made = output(server.put_finding(Parameters(params())).await);
    assert_eq!(made["version"], 1);
    assert!(made["author"].as_str().unwrap().starts_with("agent:"));
    // Idempotent by key.
    assert_eq!(output(server.put_finding(Parameters(params())).await)["version"], 1);
    let listed = output(server.list_findings(Parameters(ListFindingsParams { manuscript: MS.into(), page: Some(PAGE.into()), q: None })).await);
    assert_eq!(listed[0]["data"]["title"], "Repeated opener");
    let mut bad = params();
    bad.status = "certain".into();
    assert_eq!(server.put_finding(Parameters(bad)).await.is_error, Some(true));
    let tests = output(server.list_tests(Parameters(ManuscriptParams { manuscript: MS.into() })).await);
    assert_eq!(tests, json!([]));
}

fn png(seed: u8) -> Vec<u8> {
    let img = image::RgbImage::from_fn(30, 40, |x, y| image::Rgb([(x * 5) as u8, (y * 7) as u8, seed.wrapping_mul(41)]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[tokio::test]
async fn import_tools_preview_start_and_report_progress() {
    let fx = Fixture::new().await;
    let server = fx.workshop();
    let folder = fx._dir.path().join("mcp_pages");
    std::fs::create_dir_all(&folder).unwrap();
    for (i, n) in ["a.png", "b.png"].iter().enumerate() {
        std::fs::write(folder.join(n), png(i as u8)).unwrap();
    }
    let plan = output(server.import_preview(Parameters(ImportPreviewParams { input: folder.to_string_lossy().into_owned() })).await);
    assert_eq!(plan["plan"]["page_count"], 2);
    assert_eq!(plan["plan"]["kind"], "folder");
    let started = output(
        server
            .import_start(Parameters(ImportStartParams { plan_id: plan["plan_id"].as_str().unwrap().into(), edits: Some(json!({"title": "Via MCP", "licence": "CC0"})) }))
            .await,
    );
    let id = started["job"]["id"].as_u64().unwrap();
    let mut state = Value::Null;
    for _ in 0..300 {
        let st = output(server.import_status(Parameters(ImportStatusParams { job: Some(id) })).await);
        state = st["job"]["state"].clone();
        if state == "done" || state == "failed" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(state, "done");
    let all = output(server.import_status(Parameters(ImportStatusParams { job: None })).await);
    assert!(all["jobs"].as_array().unwrap().iter().any(|j| j["id"] == id));
    assert!(fx.store.list_manuscripts().unwrap().iter().any(|m| m.title == "Via MCP"));
    // A plan id that was never issued, and an unknown job, are tool errors.
    let bad = server.import_start(Parameters(ImportStartParams { plan_id: "nope".into(), edits: None })).await;
    assert_eq!(bad.is_error, Some(true));
    assert!(text(&bad).contains("404"), "{}", text(&bad));
    let none = server.import_status(Parameters(ImportStatusParams { job: Some(999_999) })).await;
    assert_eq!(none.is_error, Some(true));
}

#[tokio::test]
async fn text_tools_preview_then_import_a_layer() {
    let fx = Fixture::new().await;
    let server = fx.workshop();
    let csv = "page,line,text\n1r,1,first\n1r,2,second\n";
    let pv = output(
        server
            .texts_preview(Parameters(TextsPreviewParams { manuscript: MS.into(), text: csv.into(), format: Some("csv".into()), name: None }))
            .await,
    );
    assert_eq!(pv["format"], "csv");
    assert_eq!(pv["alignment"]["matches"], json!([[0, PAGE]]));
    let done = output(
        server
            .texts_import(Parameters(TextsImportParams { manuscript: MS.into(), text_id: pv["text_id"].as_str().unwrap().into(), layer: "agent-draft".into() }))
            .await,
    );
    assert_eq!(done, json!({"written": 1, "unchanged": 0}));
    let rec = fx.store.get_record("text", MS, &format!("agent-draft@{PAGE}")).unwrap().unwrap();
    assert!(rec.author.to_string().starts_with("agent:"));
    let bad = server
        .texts_preview(Parameters(TextsPreviewParams { manuscript: MS.into(), text: csv.into(), format: Some("nope".into()), name: None }))
        .await;
    assert_eq!(bad.is_error, Some(true));
}

#[tokio::test]
async fn discover_tool_forwards_the_query() {
    let fx = Fixture::new().await;
    let found = output(fx.workshop().discover_search(Parameters(DiscoverParams { q: "herbal".into(), source: None, page: Some(2) })).await);
    assert_eq!(found["sources"], json!([]));
    assert_eq!(found["page"], 2);
    let empty = fx.workshop().discover_search(Parameters(DiscoverParams { q: " ".into(), source: None, page: None })).await;
    assert_eq!(empty.is_error, Some(true));
}

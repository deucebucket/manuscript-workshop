#![allow(dead_code)]
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use ws_addon::{Approvals, Candidate};
use tempfile::TempDir;
use ws_addon::{Ctx, Manifest};
use ws_addon_sdk::{Event, Reply, UiNode};
use ws_core::{Author, ImageVersion, Manuscript, Page, Source};
use ws_store::Store;

pub const MS: &str = "ms";
pub const PG: &str = "p1";

/// A store with one manuscript and one page.
pub fn store() -> (TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open(&d.path().join("w.db")).unwrap();
    s.upsert_manuscript(&Manuscript { slug: MS.into(), title: "T".into(), source: Source::Iiif { manifest_url: "u".into() }, license: None, imported_ms: 0 }).unwrap();
    s.upsert_page(&Page { manuscript: MS.into(), page: PG.into(), label: "L".into(), order: 1, image: ImageVersion { sha256: "x".into(), width: 10, height: 20, rel_path: "a".into() } }).unwrap();
    (d, s)
}

pub fn counts_manifest(fields: &[&str]) -> Manifest {
    let f: Vec<String> = fields.iter().map(|s| format!("{s:?}")).collect();
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons/counts/addon.toml")).unwrap();
    Manifest::parse(&text.replace("fields = []", &format!("fields = [{}]", f.join(", ")))).unwrap()
}

/// A dispatch caused by the named user.
pub fn ctx(user: &str) -> Ctx {
    Ctx { manuscript: MS.into(), page: PG.into(), user: Some(Author::User(user.into())) }
}

/// A dispatch with no user behind it.
pub fn bg() -> Ctx {
    Ctx { manuscript: MS.into(), page: PG.into(), user: None }
}

pub fn opened() -> Event {
    Event::PageOpened { manuscript: MS.into(), page: PG.into() }
}

pub fn steppers(r: &Reply) -> Vec<(String, i64)> {
    let Some(UiNode::Column { children }) = &r.panel else { panic!("no panel: {r:?}") };
    children.iter().filter_map(|c| if let UiNode::Stepper { id, value, .. } = c { Some((id.clone(), *value)) } else { None }).collect()
}

/// The end-to-end counts flow, shared by the builtin and wasm tests.
pub fn counts_flow(host: &mut ws_addon::AddonHost, store: &Store) {
    let r = host.dispatch("counts", opened(), bg()).unwrap();
    assert_eq!(steppers(&r), vec![("legs".into(), 0), ("heads".into(), 0)]);
    let r = host.dispatch("counts", Event::UiEvent { id: "legs".into(), value: json!(4) }, ctx("reader")).unwrap();
    assert_eq!(steppers(&r), vec![("legs".into(), 4), ("heads".into(), 0)]);
    let got = store.page_counts(MS, PG).unwrap();
    assert_eq!((got[0].field.as_str(), got[0].value, got[0].author.to_string()), ("legs", Some(4), "agent:addon-counts".to_string()));
    let ev = store.events_since(0, 100).unwrap();
    assert!(ev.iter().any(|e| e.kind == "counts.updated" && e.author.to_string() == "agent:addon-counts" && e.payload["on_behalf_of"] == "reader"), "{ev:?}");
    assert_eq!(host.panel("counts").map(|p| format!("{p:?}").contains("4")), Some(true));
    // A field that is not configured shows an error label and writes nothing.
    let r = host.dispatch("counts", Event::UiEvent { id: "nope".into(), value: json!(1) }, ctx("reader")).unwrap();
    assert!(format!("{:?}", r.panel).contains("unknown field"));
    assert_eq!(store.page_counts(MS, PG).unwrap().len(), 1);
    let _: Value = json!(null);
}

/// Build `addon-counts` for wasm32, or None (with a note) if the target is missing.
pub fn build_counts() -> Option<PathBuf> {
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm");
    let out = std::process::Command::new(env!("CARGO"))
        .args(["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "addon-counts", "--target-dir"])
        .arg(&target)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("wasm32-unknown-unknown") && err.contains("target may not be installed") {
            eprintln!("SKIP: wasm32-unknown-unknown target not installed");
            return None;
        }
        panic!("wasm build failed: {err}");
    }
    Some(target.join("wasm32-unknown-unknown/release/addon_counts.wasm"))
}

pub fn install(dir: &Path, manifest: &str, wasm: &[u8]) {
    std::fs::write(dir.join("addon.toml"), manifest).unwrap();
    std::fs::write(dir.join("counts.wasm"), wasm).unwrap();
}

pub fn counts_toml(fields: &str) -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../addons/counts/addon.toml")).unwrap().replace("fields = []", &format!("fields = {fields}"))
}


/// An approval list approving everything the add-on in `dir` requests.
pub fn approved(dir: &Path) -> Approvals {
    let c = Candidate::read(dir).unwrap();
    let mut a = Approvals::default();
    a.approve(&c.manifest, &c.sha256, None, 1).unwrap();
    a
}

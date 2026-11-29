use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;
use ws_backup::{backup, restore, snapshot, Plan, Rclone};
use ws_core::*;
use ws_store::Store;

/// A throwaway rclone config with a `t:` remote of type `local`; the user's own config is never read.
struct Fixture {
    _dir: TempDir,
    root: PathBuf,
    remote: String,
    rc: Rclone,
    store: Store,
}

fn note(body: &str) -> NewAnnotation {
    NewAnnotation {
        manuscript: "ms-a".into(),
        page: "f1r".into(),
        region: Some(Region { image: "ab".into(), shape: Shape::Point { x: 0.5, y: 0.5 } }),
        kind: AnnotationKind::Note,
        body: body.into(),
        tags: vec!["t".into()],
        parent: None,
        fields: None,
    }
}

fn write(p: &Path, text: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("rclone.conf");
    fs::write(&cfg, "").unwrap();
    let st = Command::new("rclone").arg("--config").arg(&cfg).args(["config", "create", "t", "local"]).status().unwrap();
    assert!(st.success());
    let root = dir.path().join("project");
    fs::create_dir_all(root.join("var")).unwrap();
    let store = Store::open(&root.join("var/workshop.db")).unwrap();
    let author = Author::User("alice".into());
    for i in 0..3 {
        store.create_annotation(&note(&format!("note {i}")), &author).unwrap();
    }
    write(&root.join("data1/a.txt"), "alpha");
    write(&root.join("data2/b.txt"), "beta");
    write(&root.join("notes/skip.txt"), "not listed");
    write(&root.join("summary1.md"), "summary one");
    write(&root.join("library/ms/p.txt"), "page");
    let remote = format!("t:{}", dir.path().join("remote/bk").display());
    Fixture { _dir: dir, root, remote, rc: Rclone { config: Some(cfg) }, store }
}

fn plan(f: &Fixture) -> Plan {
    Plan {
        root: f.root.clone(),
        snapshots_dir: f.root.join("var/snapshots"),
        remote: f.remote.clone(),
        paths: ["library", "data*", "summary*.md", "missing-dir"].map(String::from).to_vec(),
        extra_dirs: vec![],
        keep: 14,
    }
}

#[test]
fn backup_then_restore_roundtrip() {
    let f = fixture();
    backup(&f.store, &plan(&f), &f.rc).unwrap();

    let out = f._dir.path().join("restored");
    let db = restore(&f.rc, &f.remote, &out).unwrap().expect("a snapshot was restored");
    let restored = Store::open(&db).unwrap();
    assert_eq!(restored.list_annotations("ms-a", "f1r").unwrap(), f.store.list_annotations("ms-a", "f1r").unwrap());
    assert_eq!(restored.events_since(0, 100).unwrap(), f.store.events_since(0, 100).unwrap());
    assert_eq!(fs::read_to_string(out.join("data1/a.txt")).unwrap(), "alpha");
    assert_eq!(fs::read_to_string(out.join("data2/b.txt")).unwrap(), "beta");
    assert_eq!(fs::read_to_string(out.join("summary1.md")).unwrap(), "summary one");
    assert_eq!(fs::read_to_string(out.join("library/ms/p.txt")).unwrap(), "page");
    assert!(!out.join("notes").exists(), "only listed paths are backed up");
}

#[test]
fn restore_never_writes_into_a_non_empty_dir() {
    let f = fixture();
    backup(&f.store, &plan(&f), &f.rc).unwrap();
    let out = f._dir.path().join("occupied");
    write(&out.join("keep.txt"), "mine");
    assert!(restore(&f.rc, &f.remote, &out).is_err());
    assert_eq!(fs::read_to_string(out.join("keep.txt")).unwrap(), "mine");
    assert!(!out.join("data1").exists());
}

#[test]
fn local_deletion_never_deletes_data_on_the_remote() {
    let f = fixture();
    backup(&f.store, &plan(&f), &f.rc).unwrap();
    fs::remove_file(f.root.join("data1/a.txt")).unwrap();
    fs::remove_file(f.root.join("summary1.md")).unwrap();
    backup(&f.store, &plan(&f), &f.rc).unwrap();
    let out = f._dir.path().join("restored");
    restore(&f.rc, &f.remote, &out).unwrap();
    assert_eq!(fs::read_to_string(out.join("data1/a.txt")).unwrap(), "alpha");
    assert_eq!(fs::read_to_string(out.join("summary1.md")).unwrap(), "summary one");
}

#[test]
fn pruned_snapshots_are_pruned_remotely_too_and_only_there() {
    let f = fixture();
    let snaps = f.root.join("var/snapshots");
    fs::create_dir_all(&snaps).unwrap();
    for i in 0..16 {
        write(&snaps.join(format!("workshop-20260101T0000{i:02}Z.db")), "x");
    }
    write(&snaps.join("unrelated.txt"), "leave me");
    backup(&f.store, &Plan { keep: 14, ..plan(&f) }, &f.rc).unwrap();
    let count = |d: &Path| fs::read_dir(d).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("workshop-")).count();
    assert_eq!(count(&snaps), 14);
    assert!(snaps.join("unrelated.txt").exists());
    let out = f._dir.path().join("restored");
    restore(&f.rc, &f.remote, &out).unwrap();
    assert_eq!(count(&out.join("var/snapshots")), 14);
}

#[test]
fn prune_keeps_the_newest_by_name() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..5 {
        write(&d.path().join(format!("workshop-20260101T00000{i}Z.db")), "x");
    }
    assert_eq!(snapshot::prune(d.path(), 2).unwrap(), 3);
    assert!(d.path().join("workshop-20260101T000004Z.db").exists());
    assert!(d.path().join("workshop-20260101T000003Z.db").exists());
    assert!(!d.path().join("workshop-20260101T000002Z.db").exists());
}

#[test]
fn extra_dirs_outside_the_root_are_copied_under_their_own_name() {
    let f = fixture();
    let outside = f._dir.path().join("elsewhere/shelf");
    write(&outside.join("x.txt"), "outside");
    let p = Plan { extra_dirs: vec![outside, f.root.join("library"), f.root.join("absent")], paths: vec![], ..plan(&f) };
    let report = backup(&f.store, &p, &f.rc).unwrap();
    assert_eq!(report.skipped.len(), 1, "{report:?}");
    assert!(report.skipped[0].ends_with("absent"));
    let out = f._dir.path().join("restored");
    restore(&f.rc, &f.remote, &out).unwrap();
    assert_eq!(fs::read_to_string(out.join("shelf/x.txt")).unwrap(), "outside");
    assert_eq!(fs::read_to_string(out.join("library/ms/p.txt")).unwrap(), "page");
}

#[test]
fn snapshots_dir_outside_the_root_is_synced_under_its_own_name() {
    let f = fixture();
    let p = Plan { snapshots_dir: f._dir.path().join("elsewhere/snaps"), paths: vec![], ..plan(&f) };
    backup(&f.store, &p, &f.rc).unwrap();
    let out = f._dir.path().join("restored");
    let db = restore(&f.rc, &f.remote, &out).unwrap().unwrap();
    assert!(db.starts_with(out.join("snaps")), "{}", db.display());
}

#[test]
fn two_sources_on_one_remote_path_are_refused() {
    let f = fixture();
    write(&f._dir.path().join("a/library/q.txt"), "q");
    let p = Plan { extra_dirs: vec![f._dir.path().join("a/library"), f.root.join("library")], paths: vec![], ..plan(&f) };
    let err = backup(&f.store, &p, &f.rc).unwrap_err().to_string();
    assert!(err.contains("same remote path") || err.contains("remote path"), "{err}");
}

#[test]
fn missing_configured_paths_are_reported() {
    let f = fixture();
    let report = backup(&f.store, &plan(&f), &f.rc).unwrap();
    assert_eq!(report.skipped, ["missing-dir"]);
}

#[test]
fn a_failing_rclone_is_an_error_for_backup_and_restore() {
    let f = fixture();
    let bad = "nosuchremote:somewhere/dir".to_string();
    let err = backup(&f.store, &Plan { remote: bad.clone(), ..plan(&f) }, &f.rc).unwrap_err();
    assert!(err.to_string().contains("rclone"), "{err}");
    let out = f._dir.path().join("restored");
    assert!(restore(&f.rc, &bad, &out).is_err());
    assert!(restore(&f.rc, "t:", &out).is_err(), "a remote root is refused");
}

#[test]
fn failed_restore_leaves_nothing_and_can_be_retried() {
    let f = fixture();
    let out = f._dir.path().join("restored");
    // Nothing has been backed up yet, so the source directory does not exist.
    assert!(restore(&f.rc, &f.remote, &out).is_err());
    assert!(!out.exists(), "no partial directory");
    let leftovers: Vec<_> = fs::read_dir(f._dir.path()).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().contains("partial")).collect();
    assert!(leftovers.is_empty());
    backup(&f.store, &plan(&f), &f.rc).unwrap();
    assert!(restore(&f.rc, &f.remote, &out).unwrap().is_some(), "retry succeeds");
}

#[test]
fn snapshots_are_complete_files_with_no_temp_leftovers() {
    let f = fixture();
    backup(&f.store, &plan(&f), &f.rc).unwrap();
    let names: Vec<String> = fs::read_dir(f.root.join("var/snapshots")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].starts_with("workshop-") && names[0].ends_with(".db"));
}

/// Nothing may be uploaded, pruned or snapshotted when the plan is refused.
fn assert_refused_untouched(f: &Fixture, p: &Plan, needle: &str) {
    let err = backup(&f.store, p, &f.rc).unwrap_err().to_string();
    assert!(err.contains(needle), "{err}");
    assert!(!f.root.join("var/snapshots").exists(), "snapshot taken before the check");
    assert!(!Path::new(f.remote.split_once(':').unwrap().1).exists(), "something was uploaded");
}

#[test]
fn paths_that_overlap_the_synced_snapshots_path_are_refused() {
    let f = fixture();
    // Equal, containing and contained: all would be copied into (or over) the synced directory.
    for pattern in ["var/snapshots", "var", "var/snapshots/inner"] {
        write(&f.root.join("var/snapshots/inner/x.txt"), "x");
        let p = Plan { paths: vec![pattern.into()], ..plan(&f) };
        let err = backup(&f.store, &p, &f.rc).unwrap_err().to_string();
        assert!(err.contains("overlaps the synced snapshots path"), "{pattern}: {err}");
        fs::remove_dir_all(f.root.join("var/snapshots")).unwrap();
    }
    // A snapshots dir outside the root lands at the top level under its own name; a path of that name collides.
    let outside = f._dir.path().join("elsewhere/docs");
    write(&f.root.join("docs/a.txt"), "a");
    let p = Plan { snapshots_dir: outside, paths: vec!["docs".into()], ..plan(&f) };
    let err = backup(&f.store, &p, &f.rc).unwrap_err().to_string();
    assert!(err.contains("overlaps the synced snapshots path"), "{err}");
}

#[test]
fn paths_colliding_with_each_other_or_with_a_library_are_refused_before_any_upload() {
    let f = fixture();
    let shelf = f._dir.path().join("elsewhere/data1");
    write(&shelf.join("x.txt"), "outside");
    // An outside directory named like a listed path would merge two sources in one remote directory.
    let p = Plan { extra_dirs: vec![shelf], paths: vec!["data1".into()], ..plan(&f) };
    assert_refused_untouched(&f, &p, "same or nested remote paths");
    // Nested paths.
    write(&f.root.join("data1/sub/y.txt"), "y");
    let p = Plan { extra_dirs: vec![], paths: vec!["data1".into(), "data1/sub".into()], ..plan(&f) };
    assert_refused_untouched(&f, &p, "same or nested remote paths");
}

#[test]
fn the_same_source_named_twice_is_uploaded_once() {
    let f = fixture();
    let p = Plan { extra_dirs: vec![f.root.join("library")], paths: vec!["library".into(), "data*".into(), "data1".into()], ..plan(&f) };
    let report = backup(&f.store, &p, &f.rc).unwrap();
    assert_eq!(report.uploaded.iter().filter(|r| *r == "library" || *r == "data1").count(), 2, "{report:?}");
}

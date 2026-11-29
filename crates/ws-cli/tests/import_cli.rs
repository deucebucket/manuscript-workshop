//! `ws import` and `ws remove` as a black box, on generated fixtures.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Env {
    _dir: tempfile::TempDir,
    config: PathBuf,
}

impl Env {
    fn new() -> Env {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let config = root.join("workshop.toml");
        std::fs::write(&config, "library_dir = \"library\"\ndata_dir = \"var\"\nweb_dist = \"dist\"\n").unwrap();
        Env { _dir: dir, config }
    }
    fn root(&self) -> PathBuf {
        self.config.parent().unwrap().to_path_buf()
    }
    fn ws(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ws")).args(args).arg("--config").arg(&self.config).output().unwrap()
    }
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn folder(root: &Path) -> String {
    let dir = root.join("my_pages");
    std::fs::create_dir_all(&dir).unwrap();
    for (i, n) in ["p2.png", "p10.png", "p1.png"].iter().enumerate() {
        image::RgbImage::from_fn(40, 30, |x, y| image::Rgb([x as u8 * 3, y as u8 * 4, i as u8 * 50])).save(dir.join(n)).unwrap();
    }
    dir.to_string_lossy().into_owned()
}

#[test]
fn dry_run_shows_the_plan_and_changes_nothing() {
    let env = Env::new();
    let dir = folder(&env.root());
    let o = env.ws(&["import", &dir, "--dry-run"]);
    assert!(o.status.success(), "{}", text(&o));
    let out = text(&o);
    assert!(out.contains("title") && out.contains("my pages"), "{out}");
    assert!(out.contains("licence") && out.contains("pages"), "{out}");
    assert!(out.contains("p1, p2, p10"), "{out}");
    assert!(!env.root().join("library").exists());
}

#[test]
fn import_waits_then_remove_needs_yes() {
    let env = Env::new();
    let dir = folder(&env.root());
    let o = env.ws(&["import", &dir, "--wait", "--title", "My pages", "--slug", "mine"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("mine: Done, 3 page(s), 0 failed"), "{}", text(&o));
    let ms_dir = env.root().join("library/manuscripts/mine");
    assert!(ms_dir.join("provenance.json").is_file());
    assert!(ms_dir.join("tiles/p1/info.json").is_file());

    // The same folder again is a duplicate.
    let o = env.ws(&["import", &dir]);
    assert!(!o.status.success());
    assert!(text(&o).contains("already in the library"), "{}", text(&o));

    let o = env.ws(&["remove", "mine"]);
    assert!(o.status.success() && text(&o).contains("nothing removed"), "{}", text(&o));
    assert!(ms_dir.is_dir());
    let o = env.ws(&["remove", "mine", "--yes"]);
    assert!(o.status.success() && text(&o).contains("removed mine: 3 page(s)"), "{}", text(&o));
    assert!(!ms_dir.exists());
    assert!(!env.ws(&["remove", "mine", "--yes"]).status.success());
}

#[test]
fn catalogue_dry_run_lists_selected_rows() {
    let env = Env::new();
    let csv = env.root().join("list.csv");
    std::fs::write(
        &csv,
        "id,title,manifest\na,First,https://example.org/iiif/a/manifest\nb,Second,https://example.org/iiif/b/manifest\n",
    )
    .unwrap();
    let c = csv.to_string_lossy().into_owned();
    let o = env.ws(&["import", "--catalogue", &c, "--rows", "b", "--dry-run"]);
    assert!(o.status.success(), "{}", text(&o));
    let out = text(&o);
    assert!(out.contains("1 of 2 rows selected") && out.contains("Second") && !out.contains("First"), "{out}");
    let o = env.ws(&["import", "--catalogue", &c]);
    assert!(!o.status.success() && text(&o).contains("--rows"), "{}", text(&o));
}

#[test]
fn import_needs_a_source() {
    let env = Env::new();
    assert!(!env.ws(&["import"]).status.success());
    assert!(!env.ws(&["import", "/no/such/place"]).status.success());
}

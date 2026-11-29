//! Scripted UI flows (`--script`). `script_check_needs_no_display` always runs; the full flow
//! needs a display and a GPU (or lavapipe), so it is ignored by default:
//!
//! ```text
//! WAYLAND_DISPLAY=<socket> VK_ICD_FILENAMES=<lavapipe icd json> WGPU_BACKEND=vulkan \
//!   cargo test -p ws-native --test script_flow -- --ignored
//! ```
use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_ws-native");

fn write_pages(dir: &Path, n: u32) {
    std::fs::create_dir_all(dir).unwrap();
    for i in 1..=n {
        let img = image::RgbImage::from_fn(300, 400, |x, y| image::Rgb([200 + (x % 40) as u8, 190 + (y % 50) as u8, 160 + (i * 10) as u8]));
        img.save(dir.join(format!("page{i}.png"))).unwrap();
    }
}

fn config(root: &Path) -> std::path::PathBuf {
    let p = root.join("workshop.toml");
    let q = |d: &str| root.join(d).display().to_string().replace('\\', "/");
    let text = format!("library_dir = \"{}\"\ndata_dir = \"{}\"\ncache_dir = \"{}\"\nweb_dist = \"{}\"\n", q("data/library"), q("data"), q("cache"), q("data/web"));
    std::fs::write(&p, text).unwrap();
    p
}

#[test]
fn script_check_needs_no_display() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("good.ws");
    std::fs::write(&good, "add ./pages\nwait-jobs\ncommand layout.comparing\nassert-tab notes\nkey Ctrl+K\nkey Escape\nquit\n").unwrap();
    let out = Command::new(BIN).args(["--script"]).arg(&good).arg("--script-check").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("7 step(s), ok"));
    let bad = dir.path().join("bad.ws");
    std::fs::write(&bad, "command no.such.command\n").unwrap();
    let out = Command::new(BIN).args(["--script"]).arg(&bad).arg("--script-check").output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no command"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
#[ignore = "needs a display and a GPU (see the module docs)"]
fn add_a_folder_then_browse_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write_pages(&root.join("New folder"), 3);
    let cfg = config(root);
    let shot = root.join("after.png");
    let script = format!(
        "wait-settled\nassert-tab library\nadd {}\nwait-jobs\nwait-settled\nassert-page page1\ncommand page.next\nwait-settled\nassert-page page2\ncommand layout.transcribing\nassert-tab transcription\ncommand theme.light\nkey Ctrl+K\nkey Escape\ncommand view.mirror\nwait-settled\nscreenshot {}\nquit\n",
        root.join("New folder").display(),
        shot.display()
    );
    let file = root.join("flow.ws");
    std::fs::write(&file, script).unwrap();
    let out = Command::new(BIN).arg("--config").arg(&cfg).arg("--ui-state").arg(root.join("ui")).arg("--script").arg(&file).args(["--size", "1200x800"]).output().unwrap();
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{log}");
    assert!(log.contains("script: done"), "{log}");
    assert!(shot.exists());
    assert!(!root.join("ui").join("workspace.json").exists(), "script runs never write the workspace");
}

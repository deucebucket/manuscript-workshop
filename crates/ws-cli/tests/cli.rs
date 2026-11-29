//! Black-box tests of the `ws` binary on fixtures in a temp dir.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

struct Env {
    _dir: tempfile::TempDir,
    config: PathBuf,
}

impl Env {
    fn new() -> Env {
        Env::with_binds("127.0.0.1:8460", "127.0.0.1:8461")
    }

    fn with_binds(browser: &str, agent: &str) -> Env {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let config = root.join("workshop.toml");
        std::fs::write(
            &config,
            format!(
                "library_dir = \"library\"\ndata_dir = \"var\"\nweb_dist = \"dist\"\n\
                 browser_bind = \"{browser}\"\nagent_bind = \"{agent}\"\n\
                 local_mode = false\nproxy_login_header = \"X-Workshop-Login\"\nagent_api = true\n\
                 [allow_logins]\n\"reader@example.com\" = \"reader\"\n"
            ),
        )
        .unwrap();
        Env { _dir: dir, config }
    }

    fn root(&self) -> PathBuf {
        self.config.parent().unwrap().to_path_buf()
    }

    fn ws(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_ws"))
            .args(args)
            .arg("--config")
            .arg(&self.config)
            .output()
            .unwrap()
    }
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn write_png(path: &Path, w: u32, h: u32, seed: u8) {
    let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([(x % 251) as u8, (y % 241) as u8, seed]));
    img.save(path).unwrap();
}

fn count_files(dir: &Path) -> usize {
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        n += if p.is_dir() { count_files(&p) } else { 1 };
    }
    n
}

fn folder_with_pages(env: &Env) -> PathBuf {
    let dir = env.root().join("scans");
    std::fs::create_dir_all(&dir).unwrap();
    write_png(&dir.join("p1.png"), 700, 500, 10);
    write_png(&dir.join("p2.png"), 640, 480, 20);
    dir
}

fn import(env: &Env, dir: &Path) -> Output {
    env.ws(&["import-folder", "--slug", "sample", "--dir", dir.to_str().unwrap(), "--title", "Sample"])
}

#[test]
fn folder_import_then_tiles_is_idempotent() {
    let env = Env::new();
    let dir = folder_with_pages(&env);
    let imp = import(&env, &dir);
    assert!(imp.status.success(), "{}", String::from_utf8_lossy(&imp.stderr));

    let first = env.ws(&["tiles", "--slug", "sample"]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    assert!(out(&first).contains("built 2, skipped 0, failed 0"), "{}", out(&first));
    let tiles = env.root().join("library/manuscripts/sample/tiles");
    for page in ["p1", "p2"] {
        let info = std::fs::read_to_string(tiles.join(page).join("info.json")).unwrap();
        let info: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(info["@id"], format!("/iiif/sample/{page}"));
    }
    let files = count_files(&tiles);
    assert!(files > 4);

    let second = env.ws(&["tiles", "--slug", "sample"]);
    assert!(second.status.success());
    assert!(out(&second).contains("built 0, skipped 2, failed 0"), "{}", out(&second));
    assert_eq!(count_files(&tiles), files);
}

#[test]
fn tiles_rebuilds_a_page_whose_image_changed() {
    let env = Env::new();
    let dir = folder_with_pages(&env);
    assert!(import(&env, &dir).status.success());
    assert!(env.ws(&["tiles", "--slug", "sample"]).status.success());

    write_png(&dir.join("p2.png"), 640, 480, 99);
    assert!(import(&env, &dir).status.success());
    let again = env.ws(&["tiles", "--slug", "sample"]);
    assert!(out(&again).contains("built 1, skipped 1, failed 0"), "{}", out(&again));
}

#[test]
fn tiles_for_an_unknown_slug_fails() {
    let env = Env::new();
    let o = env.ws(&["tiles", "--slug", "nothing"]);
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("nothing"));
}

#[test]
fn missing_config_names_the_example() {
    let o = Command::new(env!("CARGO_BIN_EXE_ws"))
        .args(["tiles", "--slug", "x", "--config", "/nonexistent/workshop.toml"])
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("workshop.example.toml"));
}

#[test]
fn agent_add_prints_only_the_token_on_stdout() {
    let env = Env::new();
    let o = env.ws(&["agent", "add", "scribe"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = out(&o);
    let token = text.trim_end_matches('\n');
    assert!(token.len() >= 20 && !token.contains(char::is_whitespace), "{text:?}");
    assert_eq!(text.matches('\n').count(), 1);
    // The token is stored and works: a second add with the same name is a distinct token.
    let again = out(&env.ws(&["agent", "add", "scribe"]));
    assert_ne!(again, text);
}

#[test]
fn agent_add_rejects_a_bad_name() {
    let env = Env::new();
    let o = env.ws(&["agent", "add", "bad name!"]);
    assert!(!o.status.success());
    assert!(out(&o).is_empty());
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_addr() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap()
}

fn status_line(addr: SocketAddr) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(200)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let req = format!("GET /api/manuscripts HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).ok()?;
    let mut text = String::new();
    s.read_to_string(&mut text).ok()?;
    text.lines().next().map(str::to_string)
}

#[test]
fn serve_starts_and_answers_401_on_both_ports() {
    let (browser, agent) = (free_addr(), free_addr());
    let env = Env::with_binds(&browser.to_string(), &agent.to_string());
    let child = Command::new(env!("CARGO_BIN_EXE_ws"))
        .args(["serve", "--config"])
        .arg(&env.config)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _server = Server(child);
    let deadline = Instant::now() + Duration::from_secs(20);
    for addr in [browser, agent] {
        let line = loop {
            if let Some(l) = status_line(addr) {
                break l;
            }
            assert!(Instant::now() < deadline, "{addr} never answered");
            std::thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(line, "HTTP/1.1 401 Unauthorized", "{addr}");
    }
}

/// Start `ws serve` with `rust_log` (if any), make one request, and return stderr.
fn serve_log(rust_log: Option<&str>) -> String {
    let (browser, agent) = (free_addr(), free_addr());
    let env = Env::with_binds(&browser.to_string(), &agent.to_string());
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ws"));
    cmd.args(["serve", "--config"]).arg(&env.config).stdout(Stdio::null()).stderr(Stdio::piped());
    cmd.env_remove("RUST_LOG");
    if let Some(v) = rust_log {
        cmd.env("RUST_LOG", v);
    }
    let mut child = cmd.spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    while status_line(browser).is_none() {
        assert!(Instant::now() < deadline, "server never answered");
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(300));
    child.kill().unwrap();
    let mut log = String::new();
    child.stderr.take().unwrap().read_to_string(&mut log).unwrap();
    child.wait().unwrap();
    log
}

#[test]
fn serve_logs_to_stderr_at_info_by_default() {
    let log = serve_log(None);
    assert!(log.contains("listening"), "{log}");
    assert!(!log.contains("started processing request"), "debug lines at the default level: {log}");
}

#[test]
fn serve_log_level_follows_rust_log() {
    let log = serve_log(Some("info,tower_http=debug"));
    assert!(log.contains("started processing request"), "{log}");
    assert!(log.contains("/api/manuscripts"), "{log}");
}

/// A throwaway rclone config (picked up through `RCLONE_CONFIG`) with a local remote `t:`.
fn rclone_env(env: &Env) -> PathBuf {
    let cfg = env.root().join("rclone.conf");
    std::fs::write(&cfg, "").unwrap();
    let st = Command::new("rclone").arg("--config").arg(&cfg).args(["config", "create", "t", "local"]).status().unwrap();
    assert!(st.success());
    cfg
}

fn ws_rclone(env: &Env, rc: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ws"))
        .args(args)
        .arg("--config")
        .arg(&env.config)
        .env("RCLONE_CONFIG", rc)
        .output()
        .unwrap()
}

#[test]
fn backup_includes_the_library_with_no_backup_table_and_restores_to_a_fresh_dir() {
    let env = Env::new();
    let rc = rclone_env(&env);
    // Config dir is the temp root, so the default backup root (../..) is above it: the library is outside it.
    let lib = env.root().join("library/manuscripts/m");
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("page.txt"), "page").unwrap();
    let remote = format!("t:{}/remote/bk", env.root().display());
    let o = ws_rclone(&env, &rc, &["backup", "--remote", &remote]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let to = env.root().join("restored");
    let o = ws_rclone(&env, &rc, &["restore", "--from", &remote, "--to", to.to_str().unwrap()]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(to.join("library/manuscripts/m/page.txt")).unwrap(), "page");
    assert_eq!(count_files(&to.join("snapshots")), 1, "the database snapshot");
    // Without a remote anywhere, the command says so instead of guessing.
    let o = ws_rclone(&env, &rc, &["backup"]);
    assert!(!o.status.success() && String::from_utf8_lossy(&o.stderr).contains("no remote"));
}

fn addon_dir(root: &Path, base: &str) -> PathBuf {
    let dir = root.join(base).join("probe");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("addon.toml"),
        "id = \"probe\"\nname = \"Probe\"\nversion = \"1\"\napi = 0\nentry = \"probe.wasm\"\n[permissions]\nread = [\"pages\"]\nwrite = [\"counts\"]\nui = [\"panel\"]\n",
    )
    .unwrap();
    std::fs::write(dir.join("probe.wasm"), b"\0asm\x01\0\0\0").unwrap();
    dir
}

#[test]
fn addon_list_approve_revoke() {
    let env = Env::new();
    let dir = addon_dir(&env.root(), "var/addons");
    let list = out(&env.ws(&["addon", "list"]));
    assert!(list.contains("probe 1 - pending approval"), "{list}");
    assert!(list.contains("write:counts: change the counts recorded on the page you are viewing"), "{list}");
    let approvals = env.root().join("approvals.toml");
    assert!(!approvals.exists(), "listing approves nothing");

    // A bad permission or an unknown add-on changes nothing.
    assert!(!env.ws(&["addon", "approve", "probe", "--only", "write:any-page"]).status.success());
    assert!(!env.ws(&["addon", "approve", "nope"]).status.success());
    assert!(!approvals.exists());

    let o = env.ws(&["addon", "approve", "probe", "--only", "read:pages,ui:panel"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = std::fs::read_to_string(&approvals).unwrap();
    assert!(text.contains("id = \"probe\"") && text.contains("read:pages") && !text.contains("write:counts"), "{text}");
    let list = out(&env.ws(&["addon", "list"]));
    assert!(list.contains("approved (asks for more)") && list.contains("write:counts"), "{list}");

    // Changing the wasm withdraws the approval.
    std::fs::write(dir.join("probe.wasm"), b"\0asm\x01\0\0\0\0\x05\x04xxxx").unwrap();
    assert!(out(&env.ws(&["addon", "list"])).contains("pending (changed since approval)"));

    assert!(env.ws(&["addon", "revoke", "probe"]).status.success());
    assert!(!std::fs::read_to_string(&approvals).unwrap().contains("probe"));
    assert!(!env.ws(&["addon", "revoke", "probe"]).status.success(), "already revoked");
}

#[test]
fn addon_dir_follows_native_section() {
    let env = Env::new();
    addon_dir(&env.root(), "elsewhere");
    let mut cfg = std::fs::read_to_string(&env.config).unwrap();
    cfg.push_str("\n[native]\naddons_dir = \"elsewhere\"\n");
    std::fs::write(&env.config, cfg).unwrap();
    assert!(out(&env.ws(&["addon", "list"])).contains("probe 1 - pending approval"));
}

#[test]
fn import_text_dry_run_writes_nothing_and_second_run_is_unchanged() {
    let env = Env::new();
    let dir = folder_with_pages(&env);
    assert!(import(&env, &dir).status.success());
    // pages are labelled by file name (p1, p2); the text names them the same way
    let file = env.root().join("lines.csv");
    std::fs::write(&file, "page,line,text\np1,1,line one\np1,2,line two\np2,1,line three\n").unwrap();
    let f = file.to_str().unwrap();

    let dry = env.ws(&["import-text", "sample", f, "--dry-run"]);
    assert!(dry.status.success(), "{}", String::from_utf8_lossy(&dry.stderr));
    assert!(out(&dry).contains("format csv: 2 page(s), 3 line(s); aligned by page label: 2 matched"), "{}", out(&dry));
    assert!(!out(&dry).contains("written"));

    let first = env.ws(&["import-text", "sample", f, "--layer", "notes"]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    assert!(out(&first).contains("layer notes: 2 page(s) written, 0 unchanged"), "{}", out(&first));
    let second = env.ws(&["import-text", "sample", f, "--layer", "notes"]);
    assert!(out(&second).contains("0 page(s) written, 2 unchanged"), "{}", out(&second));

    let bad = env.ws(&["import-text", "nope", f]);
    assert!(!bad.status.success());
}

#[test]
fn import_text_aligns_by_order_or_map_and_refuses_binary() {
    let env = Env::new();
    let dir = folder_with_pages(&env); // pages p1, p2
    assert!(import(&env, &dir).status.success());
    // Plain text without markers and a different page count: no label matches.
    let file = env.root().join("plain.txt");
    std::fs::write(&file, "alpha\nbeta\n\x0cgamma\n\x0cdelta\n").unwrap();
    let f = file.to_str().unwrap();
    let none = env.ws(&["import-text", "sample", f]);
    assert!(!none.status.success());
    let all = format!("{}{}", out(&none), String::from_utf8_lossy(&none.stderr));
    assert!(all.contains("--align order --start"), "the way out is named: {all}");

    let ord = env.ws(&["import-text", "sample", f, "--align", "order", "--start", "p2", "--dry-run"]);
    assert!(ord.status.success(), "{}", String::from_utf8_lossy(&ord.stderr));
    assert!(out(&ord).contains("aligned by order, starting at p2: 1 matched"), "{}", out(&ord));
    assert!(out(&ord).contains("only 1 manuscript page"), "{}", out(&ord));

    let map = env.root().join("map.csv");
    std::fs::write(&map, "parsed,page\n#1,p2\n#3,p1\n").unwrap();
    let done = env.ws(&["import-text", "sample", f, "--map", map.to_str().unwrap(), "--layer", "mapped"]);
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    assert!(out(&done).contains("by the given map (2 pair(s))") && out(&done).contains("2 page(s) written"), "{}", out(&done));

    let bin = env.root().join("pic.txt");
    std::fs::write(&bin, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    let refused = env.ws(&["import-text", "sample", bin.to_str().unwrap()]);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("not a text file"), "{}", String::from_utf8_lossy(&refused.stderr));
}

#[test]
fn import_accepts_one_image_file_and_lists_no_interrupted_imports() {
    let env = Env::new();
    let dir = folder_with_pages(&env);
    let one = dir.join("p1.png");
    let r = env.ws(&["import", one.to_str().unwrap(), "--title", "One leaf", "--progress"]);
    assert!(r.status.success(), "{}{}", out(&r), String::from_utf8_lossy(&r.stderr));
    assert!(out(&r).contains("one-leaf: Done, 1 page(s)"), "{}", out(&r));
    // The old spelling of --progress still works.
    let again = env.ws(&["import", one.to_str().unwrap(), "--slug", "second", "--allow-duplicate", "--wait"]);
    assert!(again.status.success(), "{}", String::from_utf8_lossy(&again.stderr));
    // Without --allow-duplicate the refusal names the flag, not an API field.
    let dup = env.ws(&["import", one.to_str().unwrap()]);
    assert!(!dup.status.success());
    let err = String::from_utf8_lossy(&dup.stderr).into_owned();
    assert!(err.contains("--allow-duplicate") && !err.contains("allow_duplicate"), "{err}");
    let list = env.ws(&["import", "--resume"]);
    assert!(list.status.success());
    assert!(out(&list).contains("no interrupted imports"), "{}", out(&list));
    let help = out(&env.ws(&["import", "--help"]));
    assert!(help.contains("Short name for the manuscript's folder") && help.contains("--pick") && help.contains("--resume"), "{help}");
}

/// `ws font check` runs the check in `ws font-check-worker` (a separate process with limits):
/// the audit's hostile fonts are refused in seconds, the control passes, and verdicts are cached.
#[test]
fn font_check_refuses_the_audit_fonts_in_a_worker() {
    let env = Env::new();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ws-api/tests/fixtures/hostile-fonts");
    let mut n = 0;
    for e in std::fs::read_dir(&fixtures).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "ttf") {
            continue;
        }
        let t = Instant::now();
        let o = env.ws(&["font", "check", p.to_str().unwrap()]);
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("control") {
            assert!(o.status.success(), "{name}: {}", String::from_utf8_lossy(&o.stderr));
            assert!(out(&o).contains("TTF ok"), "{}", out(&o));
        } else {
            assert_eq!(o.status.code(), Some(1), "{name}: {}", out(&o));
            assert!(String::from_utf8_lossy(&o.stderr).contains("not a usable font"), "{name}: {}", String::from_utf8_lossy(&o.stderr));
            n += 1;
        }
        assert!(t.elapsed() < Duration::from_secs(10), "{name} took {:?}", t.elapsed());
    }
    assert!(n >= 12);
    // the worker program answers on its own too, one JSON verdict line
    let mut w = Command::new(env!("CARGO_BIN_EXE_ws")).arg("font-check-worker").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    w.stdin.take().unwrap().write_all(&std::fs::read(fixtures.join("m3_endless_check.ttf")).unwrap()).unwrap();
    let o = w.wait_with_output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["ok"], false);
    assert!(v["reason"].as_str().unwrap().contains("nest"), "{v}");
}

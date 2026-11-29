//! A fresh install on a machine with no proxy: `ws init` (platform directories only, no flags),
//! `ws paths`, `ws serve`, a browser on this machine opening the app, and SIGHUP reloads.
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

/// `ws init` picks ports that are free when it runs: two tests doing init then serve at the same
/// time could pick the same ones, so they take turns.
static ONE_SERVER: std::sync::Mutex<()> = std::sync::Mutex::new(());

const INDEX: &str = "<!doctype html><title>fresh install app</title>";

/// A home of its own: XDG config, data and cache directories inside a temp dir.
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home { dir: tempfile::tempdir().unwrap() }
    }
    fn xdg(&self, what: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(what)
    }
    fn config(&self) -> PathBuf {
        self.xdg("config").join("manuscript-workshop").join("workshop.toml")
    }
    /// A copy of `ws` installed inside the temp home, so the web app lookup next to the binary
    /// (`../../web/dist` from `target/debug/`) never finds a build in the source checkout and the
    /// result does not depend on whether `npm run build` has been run there.
    fn bin(&self) -> PathBuf {
        let bin = self.dir.path().join("bin").join("ws");
        if !bin.exists() {
            std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
            std::fs::copy(env!("CARGO_BIN_EXE_ws"), &bin).unwrap();
        }
        bin
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(self.bin());
        c.args(args)
            .env_remove("WS_CONFIG")
            .env("XDG_CONFIG_HOME", self.xdg("config"))
            .env("XDG_DATA_HOME", self.xdg("data"))
            .env("XDG_CACHE_HOME", self.xdg("cache"));
        c
    }
    fn ws(&self, args: &[&str]) -> Output {
        self.cmd(args).output().unwrap()
    }
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// One HTTP/1.1 GET; returns the whole response as text.
fn http_get(addr: SocketAddr, path: &str, accept: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nAccept: {accept}\r\nConnection: close\r\n\r\n");
    s.write_all(req.as_bytes()).ok()?;
    let mut text = String::new();
    s.read_to_string(&mut text).ok()?;
    Some(text)
}

fn wait_up(addr: SocketAddr) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while http_get(addr, "/api/features", "*/*").is_none() {
        assert!(Instant::now() < deadline, "{addr} never answered");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn features(addr: SocketAddr) -> serde_json::Value {
    let text = http_get(addr, "/api/features", "application/json").unwrap();
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    let body = text.split_once("\r\n\r\n").unwrap().1;
    serde_json::from_str(body).unwrap_or_else(|e| panic!("{e}: {body}"))
}

fn bind_of(config: &Path, key: &str) -> SocketAddr {
    let text = std::fs::read_to_string(config).unwrap();
    let line = text.lines().find(|l| l.starts_with(key)).unwrap_or_else(|| panic!("no {key} in {text}"));
    line.split('"').nth(1).unwrap().parse().unwrap()
}

#[test]
fn init_then_serve_gives_a_working_browser_ui_without_a_proxy() {
    let _turn = ONE_SERVER.lock().unwrap_or_else(|e| e.into_inner());
    let home = Home::new();
    let init = home.ws(&["init"]);
    assert!(init.status.success(), "{}", String::from_utf8_lossy(&init.stderr));
    assert_eq!(String::from_utf8_lossy(&init.stdout).trim(), home.config().display().to_string());
    let browser = bind_of(&home.config(), "browser_bind");
    let agent = bind_of(&home.config(), "agent_bind");
    for port in [browser.port(), agent.port()] {
        assert!(port != 8460 && port != 8461, "init picks ports clear of a running workshop: {port}");
    }
    let text = std::fs::read_to_string(home.config()).unwrap();
    let again = home.ws(&["init"]);
    assert!(again.status.success() && String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert_eq!(std::fs::read_to_string(home.config()).unwrap(), text, "never overwritten");
    assert!(text.contains("local_mode = true") && text.contains("agent_api = false"), "{text}");

    // The web app, where an installed copy would be found when no build sits next to `ws`.
    let platform_web = home.xdg("data").join("manuscript-workshop").join("web");
    std::fs::create_dir_all(&platform_web).unwrap();
    std::fs::write(platform_web.join("index.html"), INDEX).unwrap();

    let paths = home.ws(&["paths"]);
    assert!(paths.status.success(), "{}", String::from_utf8_lossy(&paths.stderr));
    let shown = String::from_utf8_lossy(&paths.stdout).to_string();
    assert!(shown.contains(&home.config().display().to_string()) && shown.contains("auth mode:    local"), "{shown}");
    assert!(shown.contains("agent API:    off") && shown.contains(&format!("http://{browser}")), "{shown}");
    assert!(shown.contains(&format!("web app:      {}\n", platform_web.display())), "found the installed web app: {shown}");

    let child = home.cmd(&["serve"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let _server = Server(child);
    wait_up(browser);
    let page = http_get(browser, "/", "text/html,application/xhtml+xml").unwrap();
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.to_ascii_lowercase().contains("content-type: text/html"), "{page}");
    assert!(page.contains("<title>"), "{page}");
    let f = features(browser);
    assert_eq!(f["mode"], "local");
    assert_eq!(f["views"]["import"], true);
    assert!(TcpStream::connect_timeout(&agent, Duration::from_millis(300)).is_err(), "the agent API is off");
}

#[cfg(unix)]
#[test]
fn sighup_rereads_the_safe_parts_of_the_config() {
    let _turn = ONE_SERVER.lock().unwrap_or_else(|e| e.into_inner());
    let home = Home::new();
    assert!(home.ws(&["init"]).status.success());
    let browser = bind_of(&home.config(), "browser_bind");
    let mut child = home.cmd(&["serve"]).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, lines) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let server = Server(child);
    wait_up(browser);
    let before = features(browser);
    assert_eq!((before["views"]["counts"].clone(), before["views"]["research"].clone()), (serde_json::json!(false), serde_json::json!(true)));

    let mut text = std::fs::read_to_string(home.config()).unwrap();
    text.push_str("\n[counts]\nfields = [\"leaves\"]\n\n[views]\nresearch = false\n");
    std::fs::write(home.config(), text).unwrap();
    let pid = server.0.id().to_string();
    assert!(Command::new("kill").args(["-HUP", &pid]).status().unwrap().success());
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let f = features(browser);
        if f["views"]["counts"] == true && f["views"]["research"] == false {
            break;
        }
        assert!(Instant::now() < deadline, "SIGHUP did not apply: {f}");
        std::thread::sleep(Duration::from_millis(100));
    }
    // A change that needs a restart is not applied, and the server says so.
    let text = std::fs::read_to_string(home.config()).unwrap().replace("local_user = \"me\"", "local_user = \"someone\"");
    std::fs::write(home.config(), text).unwrap();
    assert!(Command::new("kill").args(["-HUP", &pid]).status().unwrap().success());
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut log = Vec::new();
    while !log.iter().any(|l: &String| l.contains("need a restart")) {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "no restart notice: {log:?}");
        if let Ok(l) = lines.recv_timeout(left) {
            log.push(l);
        }
    }
    assert_eq!(features(browser)["views"]["research"], false, "still serving the reloaded parts");
    drop(server);
}

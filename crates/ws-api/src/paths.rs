//! Where things live when nobody says: no path in the code is tied to one machine or user.
//!
//! The config file is found by, in order: an explicit `--config`, the `WS_CONFIG` environment
//! variable, then the platform's config directory (`$XDG_CONFIG_HOME/manuscript-workshop/` on
//! Linux, `~/Library/Application Support/...` on macOS, `%APPDATA%\...` on Windows). The current
//! directory is never searched by default: a config can name programs to run, so running the
//! workshop inside a downloaded folder must not pick up that folder's config. Only with `--dev`,
//! and only inside a verified workshop source checkout (see [`dev_checkout_config`]), is the
//! checkout's own `config/workshop.toml` used. Data and cache default to the platform's
//! data and cache directories; `--data-dir` and `--cache-dir` override whatever the config says.
use std::path::{Path, PathBuf};

pub const CONFIG_ENV: &str = "WS_CONFIG";
pub const CONFIG_FILE: &str = "workshop.toml";
const APP: &str = "manuscript-workshop";

/// The platform's standard directories for this application.
#[derive(Debug, Clone, PartialEq)]
pub struct PlatformDirs {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}

pub fn platform_dirs() -> Option<PlatformDirs> {
    let p = directories::ProjectDirs::from("", "", APP)?;
    Some(PlatformDirs { config: p.config_dir().to_path_buf(), data: p.data_dir().to_path_buf(), cache: p.cache_dir().to_path_buf() })
}

/// The config file to use (see the module docs). When none exists yet, the platform path is
/// returned (where [`write_default_config`] would put one); `None` only if there is no
/// platform config directory either. `dev_cwd` is `Some(current dir)` only under `--dev`.
pub fn locate_config(explicit: Option<&Path>, dev_cwd: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit {
        return Some(p.to_path_buf());
    }
    if let Some(p) = std::env::var_os(CONFIG_ENV).filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    if let Some(p) = dev_cwd.and_then(dev_checkout_config) {
        return Some(p);
    }
    platform_dirs().map(|d| d.config.join(CONFIG_FILE))
}

/// How [`locate_config`] came to `path`, for [`crate::Config::load_with`]: a config found by the
/// `--dev` lookup may not name programs (anyone can copy a checkout's layout).
pub fn load_options(explicit: Option<&Path>, dev_cwd: Option<&Path>, path: &Path) -> crate::LoadOptions {
    let env_set = std::env::var_os(CONFIG_ENV).is_some_and(|v| !v.is_empty());
    let by_dev = explicit.is_none() && !env_set && dev_cwd.and_then(dev_checkout_config).as_deref() == Some(path);
    crate::LoadOptions { found_by_dev_lookup: by_dev }
}

/// Under `--dev`: the config of a workshop source checkout at (or above, for `workshop/`) `cwd`.
/// A checkout is verified by its Cargo workspace (`Cargo.toml` with a `[workspace]`
/// whose members include the workshop crates) and the `ws-api` crate beside it; anything else,
/// including a bare `config/workshop.toml`, is ignored.
pub fn dev_checkout_config(cwd: &Path) -> Option<PathBuf> {
    for root in [cwd.join("workshop"), cwd.to_path_buf()] {
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).ok();
        let is_workspace = manifest.as_deref().is_some_and(|m| m.contains("[workspace]") && m.contains("crates/*"));
        let has_crate = root.join("crates").join("ws-api").join("Cargo.toml").is_file();
        let cfg = root.join("config").join(CONFIG_FILE);
        if is_workspace && has_crate && cfg.is_file() {
            return Some(cfg);
        }
    }
    None
}

/// A minimal working config: library, database and caches under `data_dir` and `cache_dir`,
/// a loopback browser listener in local mode (this machine's browser, no login), the agent API off.
/// The web app is found next to the executable unless `web_dist` is added.
pub fn default_config_text(data_dir: &Path, cache_dir: &Path) -> String {
    let q = |p: &Path| toml_string(&p.to_string_lossy());
    format!(
        "# Manuscript workshop configuration (written by `ws init`; edit freely).\n\
         # Every key is explained in config/workshop.example.toml in the source.\n\
         library_dir = {}\n\
         data_dir = {}\n\
         cache_dir = {}\n\
         browser_bind = \"127.0.0.1:8460\"\n\n\
         # Local mode: a browser on this machine is you, with no login.\n\
         local_mode = true\n\
         local_user = \"me\"\n\n\
         # The agent API (scripts, AI agents, ws-mcp) is off until you turn it on.\n\
         agent_api = false\n\
         agent_bind = \"127.0.0.1:8461\"\n",
        q(&data_dir.join("library")),
        q(data_dir),
        q(cache_dir),
    )
}

/// Where the built web app is looked for when the config does not name one: next to the
/// executable (`<exe dir>/web`, a release download), `<exe dir>/../share/manuscript-workshop/web`
/// (a Unix-style install) and `<exe dir>/../../web/dist` (a `cargo build` in a source checkout,
/// where the binary is in `target/<profile>/`). The first that holds an `index.html` wins; if none
/// does, the first candidate is returned and the server answers 404 for the web app.
pub fn find_web_dist() -> PathBuf {
    let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let Some(dir) = exe_dir else { return PathBuf::from("web") };
    let candidates = [
        dir.join("web"),
        dir.join("..").join("share").join(APP).join("web"),
        dir.join("..").join("..").join("web").join("dist"),
    ];
    candidates.iter().find(|c| c.join("index.html").is_file()).cloned().unwrap_or_else(|| candidates[0].clone())
}

fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Write [`default_config_text`] to `path` unless a file is already there. Returns whether it wrote.
pub fn write_default_config(path: &Path, data_dir: &Path, cache_dir: &Path) -> std::io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, default_config_text(data_dir, cache_dir))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_never_trusts_the_current_directory_by_default() {
        let dir = tempfile::tempdir().unwrap();
        let explicit = dir.path().join("x.toml");
        assert_eq!(locate_config(Some(&explicit), None), Some(explicit.clone()));
        assert_eq!(locate_config(Some(&explicit), Some(dir.path())), Some(explicit));
        // a generic config/ folder in the cwd is never picked up, with or without --dev
        std::fs::create_dir_all(dir.path().join("config")).unwrap();
        std::fs::write(dir.path().join("config").join(CONFIG_FILE), "").unwrap();
        assert_eq!(dev_checkout_config(dir.path()), None);
        if std::env::var_os(CONFIG_ENV).is_none() {
            let found = locate_config(None, Some(dir.path()));
            assert_ne!(found, Some(dir.path().join("config").join(CONFIG_FILE)));
            assert_eq!(found, platform_dirs().map(|d| d.config.join(CONFIG_FILE)));
        }
    }

    #[test]
    fn dev_flag_uses_only_a_verified_checkout() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("workshop");
        std::fs::create_dir_all(ws.join("config")).unwrap();
        std::fs::write(ws.join("config").join(CONFIG_FILE), "").unwrap();
        assert_eq!(dev_checkout_config(dir.path()), None, "no workspace yet");
        std::fs::write(ws.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n").unwrap();
        assert_eq!(dev_checkout_config(dir.path()), None, "no ws-api crate");
        std::fs::create_dir_all(ws.join("crates").join("ws-api")).unwrap();
        std::fs::write(ws.join("crates").join("ws-api").join("Cargo.toml"), "").unwrap();
        assert_eq!(dev_checkout_config(dir.path()), Some(ws.join("config").join(CONFIG_FILE)));
        assert_eq!(dev_checkout_config(&ws), Some(ws.join("config").join(CONFIG_FILE)));
        if std::env::var_os(CONFIG_ENV).is_none() {
            assert_eq!(locate_config(None, Some(dir.path())), Some(ws.join("config").join(CONFIG_FILE)));
            assert_ne!(locate_config(None, None), Some(ws.join("config").join(CONFIG_FILE)), "only with --dev");
        }
    }

    #[test]
    fn the_default_config_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg").join(CONFIG_FILE);
        let data = dir.path().join("da\"ta");
        assert!(write_default_config(&path, &data, &dir.path().join("cache")).unwrap());
        assert!(!write_default_config(&path, &data, &dir.path().join("cache")).unwrap(), "never overwrites");
        let cfg = crate::Config::load(&path).unwrap();
        assert_eq!(cfg.data_dir, data);
        assert_eq!(cfg.library_dir, data.join("library"));
        assert_eq!(cfg.cache_dir(), dir.path().join("cache"));
        assert!(cfg.local_mode && !cfg.agent_api, "a starter config is local-only with the agent API off");
        assert!(cfg.allow_logins.is_empty() && cfg.proxy_login_header.is_none() && cfg.assistant.is_none());
    }
}

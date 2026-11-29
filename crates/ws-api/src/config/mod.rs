//! Server configuration, loaded from `workshop.toml`.
use axum::http::uri::Authority;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use ws_core::Author;

mod access;
mod file;
#[cfg(feature = "legacy-defaults")]
mod legacy;
mod sections;

pub use access::{view_names, ViewsConfig, DEFAULT_LOGIN_HEADER, VIEW_NAMES};
pub use file::{FileTrust, LoadOptions};
pub use sections::{AssistantConfig, BackupConfig, CountsConfig, ImportConfig, LayersConfig};
#[cfg(feature = "extras")]
pub use crate::extras::KbConfig;
use file::read_config_file;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(
        "config file {} not found: run `ws init` to write a starter config (config/workshop.example.toml explains every key)",
        .0.display()
    )]
    Missing(PathBuf),
    #[error("cannot read config file {}: {source}", .path.display())]
    Read { path: PathBuf, source: std::io::Error },
    #[error("invalid config file {}: {source}", .path.display())]
    Parse { path: PathBuf, source: toml::de::Error },
    #[error("invalid config: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Deserialize)]
pub struct Config {
    /// Root of the imported manuscripts (`manuscripts/<slug>/...`).
    pub library_dir: PathBuf,
    /// Where the database and its snapshots live.
    pub data_dir: PathBuf,
    /// Rebuildable caches (overlay binaries); default `<data_dir>/cache`.
    #[serde(default)]
    pub cache_dir: Option<PathBuf>,
    /// The built web app. Left out: found next to the executable, in the source checkout or in
    /// the platform data directory (see [`crate::paths::find_web_dist`]).
    #[serde(default)]
    pub web_dist: PathBuf,
    #[serde(default = "default_browser_bind")]
    pub browser_bind: SocketAddr,
    #[serde(default = "default_agent_bind")]
    pub agent_bind: SocketAddr,
    /// The `Host` values the browser listener answers to (`host` or
    /// `host:port`, lowercase): the names a browser legitimately reaches it
    /// by. Anything else is refused, which is the defence against DNS
    /// rebinding (see `auth`). Left out or empty, `Config::load` fills in
    /// the loopback names with the `browser_bind` port.
    #[serde(default)]
    pub browser_hosts: Vec<String>,
    /// Local mode: a browser on this machine, reaching the browser listener by a loopback name
    /// with no proxy headers, is the single local user [`Config::local_user`]; no login, no header.
    /// Left out it is on in a local-first build (off with the `legacy-defaults` build feature, as
    /// configs written before it existed expect); `ws init` writes `local_mode = true`. See `auth`
    /// for the trust model.
    #[serde(default = "access::default_local_mode")]
    pub local_mode: bool,
    /// The name written on notes made in local mode.
    #[serde(default = "access::default_local_user")]
    pub local_user: String,
    /// A year that symbol provenance records may be dated against ("Before <year>": yes, no or
    /// unknown). Shown in the symbol details; unset, only records that name their own year show it.
    #[serde(default = "access::default_date_cutoff")]
    pub date_cutoff: Option<i32>,
    /// Proxy mode: the request header an authenticating reverse proxy sets to the login of the
    /// person it let through (default [`DEFAULT_LOGIN_HEADER`], if the build has one). Only read
    /// when `local_mode` is off.
    #[serde(default)]
    pub proxy_login_header: Option<String>,
    /// Proxy mode: login -> user name written as the author of that person's notes.
    #[serde(default)]
    pub allow_logins: BTreeMap<String, String>,
    /// Whether the agent listener (bearer tokens: `ws-mcp`, scripts) runs. Left out it is off in a
    /// local-first build (on with `legacy-defaults`, as before the key existed); `ws init` writes
    /// `agent_api = false`.
    #[serde(default = "access::default_agent_api")]
    pub agent_api: bool,
    /// Per-view overrides for what the web app offers (`[views]`); see [`ViewsConfig`].
    #[serde(default)]
    pub views: ViewsConfig,
    /// Defaults for `ws backup` / `ws restore`; the whole table is optional.
    #[serde(default)]
    pub backup: BackupConfig,
    /// The optional assistant (`[assistant]`); without it the chat routes answer 404.
    #[serde(default)]
    pub assistant: Option<AssistantConfig>,
    /// Per-page count fields (`[counts]`); without it the Counts panel is empty.
    #[serde(default)]
    pub counts: CountsConfig,
    /// On-demand alternative renderings of a page image (`[layers]`) as written in the file.
    /// Without it the built-in filter set is on; [`Config::layers_effective`] says what is used.
    #[serde(default)]
    pub layers: Option<LayersConfig>,
    /// `[kb]` of the extras build (see `extras`).
    #[cfg(feature = "extras")]
    #[serde(default)]
    pub kb: Option<KbConfig>,
    /// Search across open IIIF aggregators (`[discover]`); every field is optional.
    #[serde(default)]
    pub discover: ws_discover::DiscoverConfig,
    /// Import settings (`[import]`); the whole table is optional.
    #[serde(default)]
    pub import: ImportConfig,
}

impl Config {
    /// Whether the config names programs to run (`[assistant]` or `[layers]` commands, a PDF renderer).
    pub fn names_programs(&self) -> bool {
        #[cfg(feature = "extras")]
        if self.kb.is_some() {
            return true;
        }
        self.assistant.is_some() || self.layers.as_ref().is_some_and(|l| !l.is_builtin()) || !self.import.pdf_renderer.is_empty()
    }

    /// The image-layer settings in force: the external renderer when `[layers] command` is set,
    /// else the built-in filter set (also without a `[layers]` table), or `None` when
    /// `[layers] builtin = false` turned the built-in set off and no command is given.
    pub fn layers_effective(&self) -> Option<LayersConfig> {
        match &self.layers {
            None => Some(LayersConfig::default()),
            Some(l) if !l.is_builtin() || l.builtin => Some(l.clone()),
            Some(_) => None,
        }
    }

    /// Whether image layers (filters) are offered at all (cheap: no clone).
    pub fn layers_enabled(&self) -> bool {
        self.layers.as_ref().is_none_or(|l| !l.is_builtin() || l.builtin)
    }

    /// Where rebuildable caches go.
    pub fn cache_dir(&self) -> PathBuf {
        self.cache_dir.clone().unwrap_or_else(|| self.data_dir.join("cache"))
    }

    /// `--data-dir` / `--cache-dir` from the command line win over the file.
    pub fn override_dirs(&mut self, data_dir: Option<PathBuf>, cache_dir: Option<PathBuf>) {
        if let Some(d) = data_dir {
            self.data_dir = d;
        }
        if let Some(c) = cache_dir {
            self.cache_dir = Some(c);
        }
    }

    /// Where layer renderings are cached: `[layers] cache_dir`, default `<data_dir>/layers`.
    pub fn layers_cache_dir(&self) -> PathBuf {
        self.layers.as_ref().and_then(|l| l.cache_dir.clone()).unwrap_or_else(|| self.data_dir.join("layers"))
    }

    /// The header proxy mode reads the login from.
    pub fn login_header(&self) -> &str {
        self.proxy_login_header.as_deref().or(DEFAULT_LOGIN_HEADER).unwrap_or_default()
    }

    /// `"local"` or `"proxy"`: how the browser listener knows who is calling.
    pub fn mode_name(&self) -> &'static str {
        if self.local_mode {
            "local"
        } else {
            "proxy"
        }
    }

    /// The assistant's display name from `[assistant] label`, if any.
    pub fn chat_label(&self) -> Option<String> {
        self.assistant.as_ref().and_then(|a| a.label.clone())
    }
}

fn default_browser_bind() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 8460))
}

fn default_agent_bind() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 8461))
}

impl Config {
    /// Load and validate. Relative directories are resolved against the
    /// config file's own directory, so the result does not depend on the cwd.
    pub fn load(path: &Path) -> Result<Config, ConfigError> {
        Config::load_with(path, LoadOptions::default())
    }

    /// [`Config::load`] with how the file was found. The file is opened once (without following
    /// a symlink) and checked and read through that one handle, so what is checked is what is read.
    pub fn load_with(path: &Path, opts: LoadOptions) -> Result<Config, ConfigError> {
        let (text, trust) = read_config_file(path)?;
        if opts.found_by_dev_lookup {
            return Config::dev_from(path, &text);
        }
        // Every key of a config can steer code, uploads or writes, so every config must be
        // the user's own, unshared file.
        trust.require(path)?;
        Config::from_text(path, &text)
    }

    /// Parse and resolve a config's text; relative directories are relative to `path`'s directory.
    fn from_text(path: &Path, text: &str) -> Result<Config, ConfigError> {
        // Unknown keys are reported but never fatal: a config written for a newer
        // build must not stop an older binary from starting.
        for key in unknown_keys(text) {
            eprintln!("warning: {}: ignoring unknown config key `{key}`", path.display());
            tracing::warn!(config = %path.display(), "ignoring unknown config key `{key}`");
        }
        let mut cfg: Config =
            toml::from_str(text).map_err(|source| ConfigError::Parse { path: path.to_path_buf(), source })?;

        let base = std::path::absolute(path)
            .map_err(|source| ConfigError::Read { path: path.to_path_buf(), source })?
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        for dir in [&mut cfg.library_dir, &mut cfg.data_dir] {
            *dir = base.join(&*dir);
        }
        cfg.web_dist = if cfg.web_dist.as_os_str().is_empty() { crate::paths::find_web_dist() } else { base.join(&cfg.web_dist) };
        cfg.cache_dir = cfg.cache_dir.as_ref().map(|c| base.join(c));
        cfg.backup.root = base.join(&cfg.backup.root);
        #[cfg(feature = "extras")]
        if let Some(k) = &mut cfg.kb {
            k.workdir = base.join(&k.workdir);
        }
        if let Some(l) = &mut cfg.layers {
            l.workdir = l.workdir.as_ref().map(|w| base.join(w));
            l.cache_dir = l.cache_dir.as_ref().map(|c| base.join(c));
        }
        if let Some(a) = &mut cfg.assistant {
            a.root = base.join(&a.root);
            a.workdir = a.workdir.as_ref().map(|w| base.join(w));
        }
        if cfg.browser_hosts.is_empty() {
            let port = cfg.browser_bind.port();
            cfg.browser_hosts = vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        }
        for host in &mut cfg.browser_hosts {
            host.make_ascii_lowercase();
        }
        cfg.validate()?;
        Ok(cfg)
    }

    /// A config found by the `--dev` lookup in the current directory: anyone can copy a
    /// checkout, so every directory, path, program, backup, network and credential key in it is
    /// ignored (with a warning naming them) and the built-in defaults are used, with data and
    /// cache in a `dev` folder of the platform's standard directories. Only `[counts]` is kept.
    fn dev_from(path: &Path, text: &str) -> Result<Config, ConfigError> {
        let table: toml::Table = toml::from_str(text).map_err(|source| ConfigError::Parse { path: path.to_path_buf(), source })?;
        let ignored: Vec<&String> = table.keys().filter(|k| k.as_str() != "counts").collect();
        if !ignored.is_empty() {
            let keys: Vec<&str> = ignored.iter().map(|k| k.as_str()).collect();
            eprintln!("warning: {}: --dev ignores these keys and uses built-in defaults: {}", path.display(), keys.join(", "));
            tracing::warn!(config = %path.display(), "--dev ignores keys: {}", keys.join(", "));
        }
        // No fallback to a fixed name under the shared temp directory: another account could
        // have created it first.
        let d = crate::paths::platform_dirs().ok_or_else(|| {
            ConfigError::Invalid("--dev needs the platform data and cache directories (none found); give --data-dir and --cache-dir with a normal config instead".into())
        })?;
        let (data, cache) = (d.data.join("dev"), d.cache.join("dev"));
        let mut cfg = Config::from_text(path, &crate::paths::default_config_text(&data, &cache))?;
        if let Some(counts) = table.get("counts") {
            cfg.counts = counts.clone().try_into().map_err(|source| ConfigError::Parse { path: path.to_path_buf(), source })?;
        }
        // The kept table comes from an untrusted file: the merged result is checked like any config.
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        // Both auth schemes assume nothing but this machine can connect:
        // the browser listener believes an identity header, and the agent
        // listener speaks plain HTTP.
        for (name, addr) in [("browser_bind", self.browser_bind), ("agent_bind", self.agent_bind)] {
            if !addr.ip().is_loopback() {
                return Err(ConfigError::Invalid(format!("{name} = {addr} must be a loopback address")));
            }
        }
        if self.browser_bind == self.agent_bind {
            return Err(ConfigError::Invalid(format!(
                "browser_bind and agent_bind are the same address ({})",
                self.browser_bind
            )));
        }
        for host in &self.browser_hosts {
            // A bare authority: no scheme, path or userinfo.
            if host.contains('@') || host.parse::<Authority>().is_err() {
                return Err(ConfigError::Invalid(format!(
                    "browser_hosts: {host:?} is not a host or host:port, e.g. \"localhost:8460\""
                )));
            }
        }
        access::validate(self)?;
        self.counts.validate()?;
        self.import.validate()?;
        if let Some(l) = &self.layers {
            l.validate()?;
        }
        if let Some(a) = &self.assistant {
            a.validate()?;
        }
        #[cfg(feature = "extras")]
        if let Some(k) = &self.kb {
            if k.command.first().is_none_or(|c| c.trim().is_empty()) {
                return Err(ConfigError::Invalid("kb.command must name a program".to_string()));
            }
        }
        for (login, name) in &self.allow_logins {
            // An empty key would be matched by an empty identity header.
            if login.trim().is_empty() {
                return Err(ConfigError::Invalid("allow_logins: empty login".to_string()));
            }
            if !matches!(name.parse(), Ok(Author::User(_))) {
                return Err(ConfigError::Invalid(format!(
                    "allow_logins: {login:?} maps to {name:?}, which is not a plain user name"
                )));
            }
        }
        Ok(())
    }
}

/// The tables of the config and the keys each knows. `None` means the keys
/// are free-form (a map), so nothing inside is unknown.
const KNOWN: &[(&str, Option<&[&str]>)] = &[
    ("library_dir", None),
    ("data_dir", None),
    ("cache_dir", None),
    ("web_dist", None),
    ("browser_bind", None),
    ("agent_bind", None),
    ("browser_hosts", None),
    ("allow_logins", None),
    ("local_mode", None),
    ("local_user", None),
    ("date_cutoff", None),
    ("proxy_login_header", None),
    ("agent_api", None),
    // Read by the native app, not by `ws`: known, so a shared config file does not warn.
    ("native", None),
    ("backup", Some(&["remote", "paths", "root"])),
    ("assistant", Some(&["command", "args", "grounded_args", "root", "workdir", "sources", "label", "author"])),
    ("counts", Some(&["fields", "manuscripts"])),
    ("layers", Some(&["command", "builtin", "workdir", "cache_dir", "max_concurrent", "timeout_s", "nice", "env", "prerender"])),
    ("import", Some(&["pdf_renderer", "pdf_renderer_timeout_s", "max_upload_mb", "max_upload_files", "max_inbox_mb"])),
    ("discover", Some(&["enabled", "europeana_key", "min_interval_ms", "max_concurrency", "request_timeout_secs"])),
];

/// Dotted names of keys in `text` this build does not know (`layers`,
/// `backup.colour`). Text that is not valid TOML has none: parsing reports it.
pub fn unknown_keys(text: &str) -> Vec<String> {
    let Ok(table) = text.parse::<toml::Table>() else { return Vec::new() };
    let views = access::known_view_keys();
    let mut known: Vec<(&str, Option<&[&str]>)> = KNOWN.to_vec();
    known.push(("views", Some(&views)));
    #[cfg(feature = "extras")]
    known.extend_from_slice(crate::extras::CONFIG_KEYS);
    let mut out = Vec::new();
    for (key, value) in &table {
        match known.iter().find(|(k, _)| k == key) {
            None => out.push(key.clone()),
            Some((_, Some(inner))) => {
                if let Some(t) = value.as_table() {
                    out.extend(t.keys().filter(|k| !inner.contains(&k.as_str())).map(|k| format!("{key}.{k}")));
                }
            }
            Some(_) => {}
        }
    }
    out
}

//! Server configuration, loaded from `workshop.toml`.
use axum::http::uri::Authority;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use ws_core::Author;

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
    /// Root of the imported manuscripts (`manuscripts/<slug>/...`). Default `<data_dir>/library`.
    #[serde(default)]
    pub library_dir: PathBuf,
    /// Where the database and its snapshots live. Default: the platform data directory
    /// (see [`crate::paths`]).
    #[serde(default)]
    pub data_dir: PathBuf,
    /// Rebuildable caches (overlay binaries); default `<data_dir>/cache`.
    #[serde(default)]
    pub cache_dir: Option<PathBuf>,
    /// The built web app. Default: found next to the executable (see [`crate::paths::find_web_dist`]).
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
    /// Local mode (the default): a browser on this machine, reaching the browser listener by a
    /// loopback name, is the single local user [`Config::local_user`]. No login, no header.
    /// Turn it off when a reverse proxy in front of the workshop authenticates people instead.
    #[serde(default = "default_true")]
    pub local_mode: bool,
    /// The name written on notes made in local mode.
    #[serde(default = "default_local_user")]
    pub local_user: String,
    /// Proxy mode: the request header that an authenticating reverse proxy sets to the login of
    /// the person it let through. Only used with `local_mode = false`; the login must be a key of
    /// [`Config::allow_logins`].
    #[serde(default)]
    pub proxy_login_header: Option<String>,
    /// Proxy mode: login -> user name written as the author of that person's notes.
    #[serde(default)]
    pub allow_logins: BTreeMap<String, String>,
    /// Whether the agent listener (bearer tokens, used by `ws-mcp` and scripts) runs. Off by default.
    #[serde(default)]
    pub agent_api: bool,
    /// Defaults for `ws backup` / `ws restore`; the whole table is optional.
    #[serde(default)]
    pub backup: BackupConfig,
    /// The optional research assistant (`[assistant]`); without it the chat routes answer 404.
    #[serde(default)]
    pub assistant: Option<AssistantConfig>,
    /// Per-page count fields (`[counts]`); without it the Counts panel is empty.
    #[serde(default)]
    pub counts: CountsConfig,
    /// On-demand alternative renderings of a page image (`[layers]`); without it the feature is off.
    #[serde(default)]
    pub layers: Option<LayersConfig>,
    /// The optional knowledge base (`[kb]`); without it the `/api/kb/*` routes answer 404
    /// and the web app hides the "What's known" drawers and the "Check my idea" box.
    #[serde(default)]
    pub kb: Option<KbConfig>,
}

/// The external image-layer renderer and where its output is cached.
#[derive(Debug, Clone, Deserialize)]
pub struct LayersConfig {
    /// The renderer program and its leading arguments, run without a shell.
    /// `render --image <path> --out <dir>` or `version` is appended.
    pub command: Vec<String>,
    /// Working directory of the renderer; resolved against the config's directory.
    pub workdir: Option<PathBuf>,
    /// Where renderings and their tiles are cached; default `<data_dir>/layers`.
    pub cache_dir: Option<PathBuf>,
    /// Renders running at once.
    #[serde(default = "default_layers_concurrent")]
    pub max_concurrent: usize,
    /// A render that runs longer than this is killed.
    #[serde(default = "default_layers_timeout")]
    pub timeout_s: u64,
    /// Niceness the renderer runs at (0 = unchanged).
    #[serde(default = "default_layers_nice")]
    pub nice: u8,
    /// Extra environment for the renderer. Thread counts default to 1.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Layer ids rendered ahead of time for every page (`ws layers prerender`) and first on demand:
    /// a quick partial rendering that is served at once. The rest is rendered when a viewer asks for it.
    /// Empty: every render is the full set.
    #[serde(default)]
    pub prerender: Vec<String>,
}

fn default_layers_concurrent() -> usize {
    1
}
fn default_layers_timeout() -> u64 {
    900
}
fn default_layers_nice() -> u8 {
    10
}

impl LayersConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError::Invalid(format!("layers: {m}")));
        if self.command.first().is_none_or(|c| c.trim().is_empty()) || self.command.iter().any(|a| a.contains('\0')) {
            return bad("command must be a non-empty argv array naming a program");
        }
        if !(1..=8).contains(&self.max_concurrent) {
            return bad("max_concurrent must be 1-8");
        }
        if !(1..=86_400).contains(&self.timeout_s) {
            return bad("timeout_s must be 1-86400");
        }
        if self.nice > 19 {
            return bad("nice must be 0-19");
        }
        for (k, v) in &self.env {
            let ok_key = !k.is_empty()
                && !k.starts_with(|c: char| c.is_ascii_digit())
                && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            if !ok_key || v.contains('\0') {
                return bad(&format!("env: {k:?} is not a valid variable"));
            }
        }
        Ok(())
    }
}

/// A project knowledge base reached through a command-line program that prints JSON.
/// The workshop knows nothing about the project: it runs
/// `<command...> <subcommand> --json <options>` without a shell and relays the JSON.
/// Subcommands used: `status`, `search`, `known`, `idea` (see the KB tool's own docs).
#[derive(Debug, Clone, Deserialize)]
pub struct KbConfig {
    /// The program and its leading arguments.
    pub command: Vec<String>,
    /// Working directory of the program; resolved against the config's directory.
    pub workdir: PathBuf,
    /// Longest wait for a search or drawer, in seconds (default 60).
    #[serde(default = "default_kb_timeout")]
    pub timeout_secs: u64,
    /// Longest wait for "Check my idea", which may summarise through a model (default 240).
    #[serde(default = "default_kb_idea_timeout")]
    pub idea_timeout_secs: u64,
}

fn default_kb_timeout() -> u64 {
    60
}

fn default_kb_idea_timeout() -> u64 {
    240
}

impl Config {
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

    /// Where layer renderings are cached (only meaningful with `[layers]`).
    pub fn layers_cache_dir(&self) -> PathBuf {
        self.layers.as_ref().and_then(|l| l.cache_dir.clone()).unwrap_or_else(|| self.data_dir.join("layers"))
    }
}

/// Which integer fields can be recorded on each page.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CountsConfig {
    /// Fields offered for every manuscript, in display order.
    #[serde(default)]
    pub fields: Vec<String>,
    /// Manuscript slug -> fields, replacing `fields` for that manuscript.
    #[serde(default)]
    pub manuscripts: BTreeMap<String, Vec<String>>,
}

impl CountsConfig {
    /// The fields configured for a manuscript.
    pub fn fields_for(&self, slug: &str) -> &[String] {
        self.manuscripts.get(slug).unwrap_or(&self.fields)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let lists = std::iter::once(("counts.fields".to_string(), &self.fields))
            .chain(self.manuscripts.iter().map(|(m, f)| (format!("counts.manuscripts.{m}"), f)));
        for (name, fields) in lists {
            let mut seen = std::collections::BTreeSet::new();
            for f in fields {
                let ok = (1..=32).contains(&f.len())
                    && f.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                    && f.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
                if !ok {
                    return Err(ConfigError::Invalid(format!(
                        "{name}: {f:?} is not a field name (1-32 of a-z, 0-9, '_', '-')"
                    )));
                }
                if !seen.insert(f) {
                    return Err(ConfigError::Invalid(format!("{name}: duplicate field {f:?}")));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssistantConfig {
    /// The client program and its leading arguments, run without a shell.
    /// `ask`, the options and `-- <question>` are appended.
    pub command: Vec<String>,
    /// Directory the allowlisted sources are read from; resolved against the config's directory.
    #[serde(default = "default_backup_root")]
    pub root: PathBuf,
    /// Working directory of the client; default `root`. Resolved like `root`.
    pub workdir: Option<PathBuf>,
    /// Allowlisted source files: patterns relative to `root`, `*` matching within one path component.
    #[serde(default)]
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupConfig {
    /// Default rclone destination (`remote:directory`) when `--remote` is not given.
    pub remote: Option<String>,
    /// Files and directories to copy, relative to `root`; one `*` allowed in the last component.
    #[serde(default)]
    pub paths: Vec<String>,
    /// What `paths` are relative to; resolved against the config's directory.
    #[serde(default = "default_backup_root")]
    pub root: PathBuf,
}

impl Default for BackupConfig {
    fn default() -> Self {
        BackupConfig { remote: None, paths: Vec::new(), root: default_backup_root() }
    }
}

fn default_backup_root() -> PathBuf {
    PathBuf::from(".")
}

fn default_true() -> bool {
    true
}

fn default_local_user() -> String {
    "me".to_string()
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
        // Every directory is optional: data in the platform data directory, the library inside
        // it, the web app next to the executable.
        let library_explicit = !cfg.library_dir.as_os_str().is_empty();
        cfg.data_dir = if cfg.data_dir.as_os_str().is_empty() {
            crate::paths::platform_dirs().map(|d| d.data).ok_or_else(|| {
                ConfigError::Invalid("no platform data directory: set data_dir in the config".to_string())
            })?
        } else {
            base.join(&cfg.data_dir)
        };
        cfg.library_dir = if library_explicit { base.join(&cfg.library_dir) } else { cfg.data_dir.join("library") };
        cfg.web_dist =
            if cfg.web_dist.as_os_str().is_empty() { crate::paths::find_web_dist() } else { base.join(&cfg.web_dist) };
        cfg.cache_dir = cfg.cache_dir.as_ref().map(|c| base.join(c));
        cfg.backup.root = base.join(&cfg.backup.root);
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
        let (data, cache) = match crate::paths::platform_dirs() {
            Some(d) => (d.data.join("dev"), d.cache.join("dev")),
            None => (std::env::temp_dir().join("manuscript-workshop-dev"), std::env::temp_dir().join("manuscript-workshop-dev-cache")),
        };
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
        if self.local_mode && self.proxy_login_header.is_some() {
            return Err(ConfigError::Invalid(
                "proxy_login_header needs local_mode = false (a proxy and local mode cannot be combined)".to_string(),
            ));
        }
        if !self.local_mode && self.proxy_login_header.is_none() {
            return Err(ConfigError::Invalid(
                "local_mode = false needs proxy_login_header (otherwise nobody can sign in)".to_string(),
            ));
        }
        if !matches!(self.local_user.parse(), Ok(Author::User(_))) {
            return Err(ConfigError::Invalid(format!("local_user = {:?} is not a plain user name", self.local_user)));
        }
        if let Some(h) = &self.proxy_login_header {
            let ok = !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            if !ok || h.eq_ignore_ascii_case("authorization") || h.eq_ignore_ascii_case("cookie") || h.eq_ignore_ascii_case("host") {
                return Err(ConfigError::Invalid(format!("proxy_login_header = {h:?} is not a usable header name")));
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
        self.counts.validate()?;
        if let Some(l) = &self.layers {
            l.validate()?;
        }
        if let Some(a) = &self.assistant {
            if a.command.first().is_none_or(|c| c.trim().is_empty()) {
                return Err(ConfigError::Invalid("assistant.command must name a program".to_string()));
            }
        }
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
    ("proxy_login_header", None),
    ("agent_api", None),
    ("native", None),
    ("addons", None),
    ("backup", Some(&["remote", "paths", "root"])),
    ("assistant", Some(&["command", "root", "workdir", "sources"])),
    ("counts", Some(&["fields", "manuscripts"])),
    ("layers", Some(&["command", "workdir", "cache_dir", "max_concurrent", "timeout_s", "nice", "env", "prerender"])),
    ("kb", Some(&["command", "workdir", "timeout_secs", "idea_timeout_secs"])),
];

/// Dotted names of keys in `text` this build does not know (`layers`,
/// `backup.colour`). Text that is not valid TOML has none: parsing reports it.
pub fn unknown_keys(text: &str) -> Vec<String> {
    let Ok(table) = text.parse::<toml::Table>() else { return Vec::new() };
    let mut out = Vec::new();
    for (key, value) in &table {
        match KNOWN.iter().find(|(k, _)| k == key) {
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

/// How a config file was found.
#[derive(Debug, Clone, Copy, Default)]
pub struct LoadOptions {
    /// Found by the `--dev` lookup in the current directory rather than named explicitly.
    pub found_by_dev_lookup: bool,
}

/// What was learned about the config file from the handle it was read through.
#[derive(Debug, Default)]
pub struct FileTrust {
    problems: Vec<String>,
}

impl FileTrust {
    /// Every config must be trustworthy: a regular file (not a symlink), owned by
    /// the current user, not writable by group or others, in a directory others cannot swap it in.
    pub fn require(&self, path: &Path) -> Result<(), ConfigError> {
        if self.problems.is_empty() {
            return Ok(());
        }
        Err(ConfigError::Invalid(format!("config {}: {}; refusing to load it", path.display(), self.problems.join(", "))))
    }
}

/// Open the config once, without following a symlink, and read it and its metadata from that
/// handle. Trust problems are collected for [`FileTrust::require`]; a `--dev` config ignores them
/// because it keeps none of its privileged keys.
fn read_config_file(path: &Path) -> Result<(String, FileTrust), ConfigError> {
    use std::io::Read;
    let read_err = |source: std::io::Error| match source.kind() {
        std::io::ErrorKind::NotFound => ConfigError::Missing(path.to_path_buf()),
        _ => ConfigError::Read { path: path.to_path_buf(), source },
    };
    let mut trust = FileTrust::default();
    let mut file = match open_no_follow(path) {
        Ok(f) => f,
        // A symlink: never trusted (refused, except under --dev where its keys are ignored anyway).
        Err(e) if is_symlink_error(&e) => {
            trust.problems.push("it is a symlink".into());
            std::fs::File::open(path).map_err(read_err)?
        }
        Err(e) => return Err(read_err(e)),
    };
    let meta = file.metadata().map_err(read_err)?;
    if !meta.is_file() {
        return Err(ConfigError::Invalid(format!("{} is not a regular file", path.display())));
    }
    owner_problems(&meta, path, &mut trust);
    let mut text = String::new();
    file.read_to_string(&mut text).map_err(read_err)?;
    Ok((text, trust))
}

#[cfg(unix)]
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC).open(path)
}

#[cfg(not(unix))]
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::File::open(path)
}

fn is_symlink_error(e: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        e.raw_os_error() == Some(libc::ELOOP)
    }
    #[cfg(not(unix))]
    {
        let _ = e;
        false
    }
}

#[cfg(unix)]
fn owner_problems(meta: &std::fs::Metadata, path: &Path, trust: &mut FileTrust) {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if meta.uid() != me {
        trust.problems.push(format!("it is owned by uid {}, not by you (uid {me})", meta.uid()));
    }
    if meta.mode() & 0o022 != 0 {
        trust.problems.push("group or others can write to it (run `chmod go-w` on it)".into());
    }
    // A directory others can write to (without the sticky bit) lets them replace the file.
    let dir = std::path::absolute(path).ok().and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(dir) = dir {
        match std::fs::metadata(&dir) {
            Ok(d) if d.mode() & 0o022 != 0 && d.mode() & 0o1000 == 0 => {
                trust.problems.push(format!("its directory {} is writable by group or others", dir.display()));
            }
            Ok(_) => {}
            Err(_) => trust.problems.push("its directory cannot be checked".into()),
        }
    }
}

#[cfg(not(unix))]
fn owner_problems(_meta: &std::fs::Metadata, _path: &Path, _trust: &mut FileTrust) {}

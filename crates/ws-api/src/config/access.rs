//! Who may use the browser listener (local or proxy mode), whether the agent listener runs, and
//! which views the web app offers. See `auth` for the trust model.
use super::{Config, ConfigError};
use serde::Deserialize;
use ws_core::Author;

/// The identity header proxy mode reads when `proxy_login_header` is not set. A local-first build
/// has none: proxy mode then needs `proxy_login_header`.
#[cfg(feature = "legacy-defaults")]
pub const DEFAULT_LOGIN_HEADER: Option<&str> = Some(super::legacy::LOGIN_HEADER);
/// The identity header proxy mode reads when `proxy_login_header` is not set. A local-first build
/// has none: proxy mode then needs `proxy_login_header`.
#[cfg(not(feature = "legacy-defaults"))]
pub const DEFAULT_LOGIN_HEADER: Option<&str> = None;

/// The views `GET /api/features` reports, in order. `import` is always on and not listed here.
pub const VIEW_NAMES: &[&str] =
    &["lab", "fonts", "groups", "atlas", "label", "explore", "research", "tests", "chat", "kb", "filters", "counts", "addons"];

/// `[views]`: optional per-view switches. A view the build or the config cannot serve (no
/// `[assistant]` for `chat`, a build without the research extras for `atlas`) stays off whatever
/// is written here; otherwise `true` shows it even with no data yet and `false` hides it.
/// Left out, a view is shown when it has something to show (see `routes_features`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ViewsConfig {
    pub lab: Option<bool>,
    pub fonts: Option<bool>,
    pub groups: Option<bool>,
    pub atlas: Option<bool>,
    pub label: Option<bool>,
    pub explore: Option<bool>,
    pub research: Option<bool>,
    pub tests: Option<bool>,
    pub chat: Option<bool>,
    pub kb: Option<bool>,
    pub filters: Option<bool>,
    pub counts: Option<bool>,
    pub addons: Option<bool>,
}

impl ViewsConfig {
    /// The override for a view named in [`VIEW_NAMES`].
    pub fn get(&self, view: &str) -> Option<bool> {
        match view {
            "lab" => self.lab,
            "fonts" => self.fonts,
            "groups" => self.groups,
            "atlas" => self.atlas,
            "label" => self.label,
            "explore" => self.explore,
            "research" => self.research,
            "tests" => self.tests,
            "chat" => self.chat,
            "kb" => self.kb,
            "filters" => self.filters,
            "counts" => self.counts,
            "addons" => self.addons,
            _ => None,
        }
    }
}

pub(super) fn default_local_user() -> String {
    "me".to_string()
}

/// `local_mode` when the key is left out: off in a build with `legacy-defaults` (configs written
/// before the key existed), on in a local-first build.
pub(super) fn default_local_mode() -> bool {
    !cfg!(feature = "legacy-defaults")
}

/// `agent_api` when the key is left out: on with `legacy-defaults`, off in a local-first build.
pub(super) fn default_agent_api() -> bool {
    cfg!(feature = "legacy-defaults")
}

/// Headers that must never carry an identity: the proxy cannot be trusted to strip them.
const RESERVED_HEADERS: [&str; 5] = ["authorization", "cookie", "host", "origin", "content-type"];

pub(super) fn validate(cfg: &Config) -> Result<(), ConfigError> {
    let bad = |m: String| Err(ConfigError::Invalid(m));
    if cfg.local_mode && cfg.proxy_login_header.is_some() {
        return bad("proxy_login_header needs local_mode = false (local mode reads no identity header)".into());
    }
    if !cfg.local_mode && cfg.proxy_login_header.is_none() && DEFAULT_LOGIN_HEADER.is_none() {
        return bad("local_mode = false needs proxy_login_header (the header your authenticating proxy sets)".into());
    }
    if !matches!(cfg.local_user.parse(), Ok(Author::User(_))) {
        return bad(format!("local_user = {:?} is not a plain user name", cfg.local_user));
    }
    if let Some(h) = &cfg.proxy_login_header {
        let ok = !h.is_empty() && h.len() <= 64 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !ok || RESERVED_HEADERS.iter().any(|r| h.eq_ignore_ascii_case(r)) {
            return bad(format!("proxy_login_header = {h:?} is not a usable header name"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_view_name_has_an_override() {
        let all: ViewsConfig = toml::from_str(&VIEW_NAMES.iter().map(|v| format!("{v} = false\n")).collect::<String>()).unwrap();
        assert!(VIEW_NAMES.iter().all(|v| all.get(v) == Some(false)));
        assert_eq!(ViewsConfig::default().get("lab"), None);
        assert_eq!(all.get("import"), None, "import is not switchable");
    }
}

//! Who may use the browser listener (local or proxy mode), whether the agent listener runs, and
//! which views the web app offers. See `auth` for the trust model.
use super::{Config, ConfigError};
use serde::Deserialize;
use std::collections::BTreeMap;
use ws_core::Author;

/// The identity header proxy mode reads when `proxy_login_header` is not set. A local-first build
/// has none: proxy mode then needs `proxy_login_header`.
#[cfg(feature = "legacy-defaults")]
pub const DEFAULT_LOGIN_HEADER: Option<&str> = Some(super::legacy::LOGIN_HEADER);
/// The identity header proxy mode reads when `proxy_login_header` is not set. A local-first build
/// has none: proxy mode then needs `proxy_login_header`.
#[cfg(not(feature = "legacy-defaults"))]
pub const DEFAULT_LOGIN_HEADER: Option<&str> = None;

/// The views `GET /api/features` reports in every build, in order. `import` is always on and not
/// listed here; a build with extras adds its own (see [`view_names`]).
pub const VIEW_NAMES: &[&str] = &["lab", "findings", "chat", "filters", "counts", "addons"];

/// Every view this build knows: [`VIEW_NAMES`] and the views of the extras, if compiled in.
pub fn view_names() -> Vec<&'static str> {
    #[allow(unused_mut)]
    let mut out = VIEW_NAMES.to_vec();
    #[cfg(feature = "extras")]
    out.extend_from_slice(crate::extras::VIEWS);
    out
}

/// `[views]`: optional per-view switches, `<view> = true|false`. A view the build or the config
/// cannot serve (no `[assistant]` for `chat`) stays off whatever is written here; otherwise `true`
/// shows it even with no data yet and `false` hides it. Left out, a view is shown when it has
/// something to show (see `routes_features`). Names this build does not know are reported as
/// unknown keys and otherwise ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewsConfig(BTreeMap<String, bool>);

impl<'de> Deserialize<'de> for ViewsConfig {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[allow(unused_mut)]
        let mut map = BTreeMap::<String, bool>::deserialize(d)?;
        #[cfg(feature = "legacy-defaults")]
        for (old, new) in super::legacy::VIEW_ALIASES {
            if let Some(v) = map.remove(*old) {
                map.entry((*new).to_string()).or_insert(v);
            }
        }
        Ok(ViewsConfig(map))
    }
}

impl ViewsConfig {
    /// The override for a view, if the config has one.
    pub fn get(&self, view: &str) -> Option<bool> {
        self.0.get(view).copied()
    }

    /// Set an override (tests and tools that build a config in code).
    pub fn set(&mut self, view: &str, on: bool) {
        self.0.insert(view.to_string(), on);
    }
}

/// Names accepted inside `[views]` without an unknown-key warning.
pub(super) fn known_view_keys() -> Vec<&'static str> {
    #[allow(unused_mut)]
    let mut out = view_names();
    #[cfg(feature = "legacy-defaults")]
    out.extend(super::legacy::VIEW_ALIASES.iter().map(|(old, _)| *old));
    out
}

pub(super) fn default_local_user() -> String {
    "me".to_string()
}

/// `local_mode` when the key is left out: off in a build with `legacy-defaults` (configs written
/// before the key existed), on in a local-first build.
pub(super) fn default_local_mode() -> bool {
    !cfg!(feature = "legacy-defaults")
}

/// `date_cutoff` when the key is left out: none in a generic build.
pub(super) fn default_date_cutoff() -> Option<i32> {
    #[cfg(feature = "legacy-defaults")]
    return Some(super::legacy::DATE_CUTOFF);
    #[cfg(not(feature = "legacy-defaults"))]
    None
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
    fn every_view_name_can_be_switched() {
        let names = view_names();
        let all: ViewsConfig = toml::from_str(&names.iter().map(|v| format!("{v} = false\n")).collect::<String>()).unwrap();
        assert!(names.iter().all(|v| all.get(v) == Some(false)));
        assert_eq!(ViewsConfig::default().get("lab"), None);
        assert_eq!(all.get("import"), None, "import is not switchable");
    }
}

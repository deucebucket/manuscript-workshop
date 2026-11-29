//! `addon.toml`: identity, API version, permissions and default settings.
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("addon.toml: {0}")]
    Parse(String),
    #[error("invalid manifest: {0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct Permissions {
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub write: Vec<String>,
    #[serde(default)]
    pub ui: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    /// File name of the `.wasm` next to the manifest; absent for built-ins.
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub settings: toml::Table,
}

fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Manifest {
    /// Parse and validate.
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        let m: Manifest = toml::from_str(text).map_err(|e| ManifestError::Parse(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        let bad = |s: String| Err(ManifestError::Invalid(s));
        if !valid_id(&self.id) {
            return bad(format!("id {:?} must be 1-40 of a-z 0-9 -", self.id));
        }
        if self.name.trim().is_empty() || self.version.trim().is_empty() {
            return bad("name and version must not be empty".into());
        }
        if self.api != ws_addon_sdk::API_VERSION {
            return bad(format!("api {} is not supported (this host speaks {})", self.api, ws_addon_sdk::API_VERSION));
        }
        if let Some(e) = &self.entry {
            if e.is_empty() || e.contains(['/', '\\']) || e.starts_with('.') || e.contains('\0') {
                return bad(format!("entry {e:?} must be a plain file name"));
            }
        }
        let own = format!("records:addon.{}", self.id);
        let groups: [(&str, &[String], &[&str]); 3] = [
            ("read", &self.permissions.read, &["pages", "counts", "overlays", "discover"]),
            ("write", &self.permissions.write, &["counts", "any-page", "import"]),
            ("ui", &self.permissions.ui, &["panel", "layer", "tool"]),
        ];
        for (group, given, known) in groups {
            for p in given {
                let own_records = group != "ui" && *p == own;
                if !own_records && !known.contains(&p.as_str()) {
                    return bad(format!("unknown permission {group}:{p}"));
                }
            }
        }
        Ok(())
    }

    /// Every permission as `group:name`, e.g. `read:pages`, `write:records:addon.x`.
    pub fn granted(&self) -> Vec<String> {
        let p = &self.permissions;
        let tag = |g: &str, v: &Vec<String>| v.iter().map(|n| format!("{g}:{n}")).collect::<Vec<_>>();
        [tag("read", &p.read), tag("write", &p.write), tag("ui", &p.ui)].concat()
    }

    /// Default settings as JSON, with `overrides` (an object) merged over the top level.
    pub fn settings_json(&self, overrides: Option<&Value>) -> Value {
        let mut base = serde_json::to_value(&self.settings).unwrap_or(Value::Null);
        if let (Some(b), Some(Value::Object(o))) = (base.as_object_mut(), overrides) {
            for (k, v) in o {
                b.insert(k.clone(), v.clone());
            }
        }
        base
    }
}

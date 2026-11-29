//! Where add-on files live relative to the app's config file.
use std::path::{Path, PathBuf};

/// `approvals.toml`, in the same directory as the config file.
pub fn approvals_path(config: &Path) -> PathBuf {
    config.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")).join("approvals.toml")
}

/// The add-ons directory: `[native] addons_dir` of the config (relative to the
/// config's directory) if present, else `<data_dir>/addons`.
pub fn addons_dir(config: &Path, data_dir: &Path) -> PathBuf {
    #[derive(serde::Deserialize)]
    struct Native {
        addons_dir: Option<PathBuf>,
    }
    #[derive(serde::Deserialize)]
    struct Whole {
        native: Option<Native>,
    }
    let configured = std::fs::read_to_string(config)
        .ok()
        .and_then(|t| toml::from_str::<Whole>(&t).ok())
        .and_then(|w| w.native)
        .and_then(|n| n.addons_dir);
    match configured {
        Some(d) => config.parent().unwrap_or(Path::new("")).join(d),
        None => data_dir.join("addons"),
    }
}

//! The per-user workspace file (`workspace.json` in the platform data directory, or the
//! directory given with `--ui-state`): the layout, saved layouts, toolbars, theme, motion and
//! recently used commands. Panels are saved by id; on load, a panel that no longer exists (a
//! removed add-on, an unknown id) is dropped without error. Writes go through a background thread.
use super::Panel;
use crate::theme::ThemePref;
use crate::toolbar::ToolbarConf;
use egui_dock::DockState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Sender};

pub const FILE: &str = "workspace.json";
const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiState {
    pub version: u32,
    #[serde(default)]
    pub layout: Option<DockState<String>>,
    /// Layouts saved with "Save layout as…".
    #[serde(default)]
    pub saved: BTreeMap<String, DockState<String>>,
    #[serde(default = "crate::toolbar::default_toolbars")]
    pub toolbars: Vec<ToolbarConf>,
    #[serde(default)]
    pub theme: ThemePref,
    #[serde(default)]
    pub reduced_motion: bool,
    /// Performance details in the status bar.
    #[serde(default)]
    pub perf: bool,
    #[serde(default)]
    pub recent: Vec<String>,
    /// Add-ons whose panel the person closed (not re-added when they start).
    #[serde(default)]
    pub closed_addons: Vec<String>,
    /// The view tools: orientation, the view toolbar's place, the filter pages open with.
    #[serde(default)]
    pub view_tools: crate::viewtools::ToolsConf,
    /// The text pane: layer, alphabet, text over the image.
    #[serde(default)]
    pub text: crate::textpane::TextConf,
}

impl Default for UiState {
    fn default() -> UiState {
        UiState { version: VERSION, layout: None, saved: BTreeMap::new(), toolbars: crate::toolbar::default_toolbars(), theme: ThemePref::Dark, reduced_motion: false, perf: false, recent: Vec::new(), closed_addons: Vec::new(), view_tools: Default::default(), text: Default::default() }
    }
}

/// A layout as saved: panels by id.
pub fn to_saved(dock: &DockState<Panel>) -> DockState<String> {
    dock.map_tabs(|p| p.id())
}

/// A saved layout with the panels that exist now. `None` when nothing is left.
pub fn from_saved(saved: &DockState<String>, addon_known: impl Fn(&str) -> bool) -> Option<DockState<Panel>> {
    let dock = saved.filter_map_tabs(|id| Panel::parse(id, &addon_known));
    let any = dock.iter_all_tabs().next().is_some();
    any.then_some(dock)
}

/// The dock keeps not-yet-laid-out rectangles as infinities, which JSON writes as `null`; they
/// are recomputed on the first frame, so a `null` coordinate reads back as 0.
fn repair(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if x.is_null() && (k == "x" || k == "y") {
                    *x = serde_json::json!(0.0);
                } else {
                    repair(x);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(repair),
        _ => {}
    }
}

fn parse(text: &str) -> Result<UiState, serde_json::Error> {
    let mut v: serde_json::Value = serde_json::from_str(text)?;
    repair(&mut v);
    serde_json::from_value(v)
}

impl UiState {
    /// Read the state; a missing file is the default, a damaged one is set aside (renamed with
    /// `.bad`) and reported.
    pub fn load(dir: &Path) -> (UiState, Option<String>) {
        let path = dir.join(FILE);
        let Ok(text) = std::fs::read_to_string(&path) else { return (UiState::default(), None) };
        match parse(&text) {
            Ok(s) => (s, None),
            Err(e) => {
                let _ = std::fs::rename(&path, dir.join(format!("{FILE}.bad")));
                (UiState::default(), Some(format!("{}: {e}; started with the default layout", path.display())))
            }
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Writes the state off the UI thread, atomically (temporary file, then rename), skipping
/// unchanged text.
pub struct Saver {
    tx: Option<Sender<String>>,
    dir: Option<PathBuf>,
    last: String,
}

impl Saver {
    /// `dir: None` keeps nothing (automation runs and machines without a data directory).
    pub fn new(dir: Option<PathBuf>, initial: String) -> Saver {
        let keep = dir.clone();
        let tx = dir.map(|dir| {
            let (tx, rx) = channel::<String>();
            std::thread::Builder::new()
                .name("ws-workspace-save".into())
                .spawn(move || {
                    while let Ok(mut text) = rx.recv() {
                        while let Ok(newer) = rx.try_recv() {
                            text = newer;
                        }
                        if let Err(e) = write_atomic(&dir, &text) {
                            crate::applog::warn(format!("could not save the workspace: {e}"));
                        }
                    }
                })
                .ok()
                .map(|_| tx)
        });
        Saver { tx: tx.flatten(), dir: keep, last: initial }
    }

    /// Write now, on this thread (when the app closes).
    pub fn save_now(&mut self, state: &UiState) {
        let text = state.to_json();
        if let Some(dir) = self.dir.as_ref().filter(|_| text != self.last) {
            if let Err(e) = write_atomic(dir, &text) {
                crate::applog::warn(format!("could not save the workspace: {e}"));
            }
        }
        self.last = text;
    }

    pub fn save(&mut self, state: &UiState) {
        let text = state.to_json();
        if text != self.last {
            if let Some(tx) = &self.tx {
                let _ = tx.send(text.clone());
            }
            self.last = text;
        }
    }
}

fn write_atomic(dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, dir.join(FILE))
}

#[cfg(test)]
mod tests {
    use super::super::presets;
    use super::*;

    #[test]
    fn round_trip_keeps_layout_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = UiState { theme: ThemePref::Dark, reduced_motion: true, recent: vec!["view.fit".into()], ..Default::default() };
        let dock = presets::build("transcribing", &["counts".to_string()]);
        s.layout = Some(to_saved(&dock));
        s.saved.insert("Mine".into(), to_saved(&presets::build("comparing", &[])));
        s.toolbars[0].items.push("view.mirror".into());
        write_atomic(dir.path(), &s.to_json()).unwrap();
        let (back, err) = UiState::load(dir.path());
        assert!(err.is_none());
        assert_eq!((back.theme, back.reduced_motion, &back.recent, &back.toolbars), (s.theme, s.reduced_motion, &s.recent, &s.toolbars));
        assert_eq!(back.saved.keys().collect::<Vec<_>>(), vec!["Mine"]);
        let restored = from_saved(back.layout.as_ref().unwrap(), |a| a == "counts").unwrap();
        let ids = |d: &DockState<Panel>| d.iter_all_tabs().map(|(_, t)| t.id()).collect::<Vec<_>>();
        assert_eq!(ids(&restored), ids(&dock));
    }

    #[test]
    fn unknown_and_removed_panels_are_dropped_without_error() {
        let dock = presets::build("reading", &["gone".to_string(), "kept".to_string()]);
        let mut saved = to_saved(&dock);
        // A panel id from some other version.
        saved.push_to_first_leaf("not-a-panel".to_string());
        let json = serde_json::to_string(&UiState { layout: Some(saved), ..Default::default() }).unwrap();
        let state = parse(&json).unwrap();
        let restored = from_saved(state.layout.as_ref().unwrap(), |a| a == "kept").unwrap();
        let ids: Vec<String> = restored.iter_all_tabs().map(|(_, t)| t.id()).collect();
        assert!(ids.contains(&"addon:kept".to_string()) && ids.contains(&"viewer".to_string()));
        assert!(!ids.iter().any(|i| i == "addon:gone" || i == "not-a-panel"), "{ids:?}");
        // Nothing known at all: no layout (the caller falls back to a preset).
        let mut only = DockState::new(vec!["addon:gone".to_string()]);
        only.push_to_first_leaf("nope".into());
        assert!(from_saved(&only, |_| false).is_none());
    }

    #[test]
    fn damaged_or_missing_files_fall_back_to_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (s, err) = UiState::load(dir.path());
        assert!(err.is_none() && s.layout.is_none());
        std::fs::write(dir.path().join(FILE), "{ not json").unwrap();
        let (s, err) = UiState::load(dir.path());
        assert!(err.is_some() && s.layout.is_none());
        assert!(dir.path().join(format!("{FILE}.bad")).exists(), "kept for inspection");
        // Old files without the newer fields still load.
        std::fs::write(dir.path().join(FILE), r#"{"version": 1}"#).unwrap();
        let (s, err) = UiState::load(dir.path());
        assert!(err.is_none() && !s.toolbars.is_empty());
    }

    #[test]
    fn the_saver_writes_in_the_background() {
        let dir = tempfile::tempdir().unwrap();
        let mut saver = Saver::new(Some(dir.path().to_path_buf()), String::new());
        let s = UiState { theme: ThemePref::Light, ..Default::default() };
        saver.save(&s);
        let path = dir.path().join(FILE);
        let start = std::time::Instant::now();
        while !path.exists() && start.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(UiState::load(dir.path()).0.theme, ThemePref::Light);
        let mut none = Saver::new(None, String::new());
        none.save(&s); // keeps nothing, never fails
    }
}

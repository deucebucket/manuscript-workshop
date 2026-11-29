//! The docking workspace: every panel is a tab in an `egui_dock` layout that can be split,
//! dragged, resized, closed, re-opened and torn off into a floating window. Named presets,
//! saved layouts and the per-user state file live in [`presets`] and [`persist`].
pub mod persist;
pub mod presets;
pub mod tabs;

use egui_dock::{DockState, NodeIndex, NodePath, SurfaceIndex};
use egui_phosphor::regular as ic;

/// A tab of the workspace.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Panel {
    Library,
    Viewer,
    Layers,
    Transcription,
    Notes,
    Inspector,
    Search,
    Jobs,
    Log,
    Settings,
    Tags,
    Items,
    /// An add-on's panel (and its approval card), by add-on id.
    Addon(String),
}

impl Panel {
    pub const CORE: [Panel; 12] = [Panel::Library, Panel::Viewer, Panel::Layers, Panel::Transcription, Panel::Notes, Panel::Inspector, Panel::Search, Panel::Jobs, Panel::Log, Panel::Settings, Panel::Tags, Panel::Items];

    /// Stable id, as saved in layouts.
    pub fn id(&self) -> String {
        match self {
            Panel::Library => "library".into(),
            Panel::Viewer => "viewer".into(),
            Panel::Layers => "layers".into(),
            Panel::Transcription => "transcription".into(),
            Panel::Notes => "notes".into(),
            Panel::Inspector => "inspector".into(),
            Panel::Search => "search".into(),
            Panel::Jobs => "jobs".into(),
            Panel::Log => "log".into(),
            Panel::Settings => "settings".into(),
            Panel::Tags => "tags".into(),
            Panel::Items => "items".into(),
            Panel::Addon(id) => format!("addon:{id}"),
        }
    }

    /// The panel an id names, if it exists: core ids always, add-on ids only when `addon_known`.
    pub fn parse(id: &str, addon_known: impl Fn(&str) -> bool) -> Option<Panel> {
        if let Some(a) = id.strip_prefix("addon:") {
            return addon_known(a).then(|| Panel::Addon(a.to_string()));
        }
        Panel::CORE.into_iter().find(|p| p.id() == id)
    }

    pub fn title(&self) -> &str {
        match self {
            Panel::Library => "Library",
            Panel::Viewer => "Page",
            Panel::Layers => "Layers",
            Panel::Transcription => "Transcription",
            Panel::Notes => "Notes and findings",
            Panel::Inspector => "Inspector",
            Panel::Search => "Search",
            Panel::Jobs => "Jobs",
            Panel::Log => "Log",
            Panel::Settings => "Settings",
            Panel::Tags => "Tag palette",
            Panel::Items => "Items shelf",
            Panel::Addon(id) => id,
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Panel::Library => ic::BOOKS,
            Panel::Viewer => ic::IMAGE,
            Panel::Layers => ic::STACK,
            Panel::Transcription => ic::ARTICLE,
            Panel::Notes => ic::CHAT_TEXT,
            Panel::Inspector => ic::INFO,
            Panel::Search => ic::MAGNIFYING_GLASS,
            Panel::Jobs => ic::LIST_CHECKS,
            Panel::Log => ic::TERMINAL_WINDOW,
            Panel::Settings => ic::GEAR_SIX,
            Panel::Tags => ic::TAG,
            Panel::Items => ic::BOOKMARKS_SIMPLE,
            Panel::Addon(_) => ic::PUZZLE_PIECE,
        }
    }
}

/// The dock layout and what changes it.
pub struct Workspace {
    pub dock: DockState<Panel>,
}

impl Workspace {
    pub fn new(dock: DockState<Panel>) -> Workspace {
        Workspace { dock }
    }

    pub fn panels(&self) -> Vec<Panel> {
        self.dock.iter_all_tabs().map(|(_, t)| t.clone()).collect()
    }

    pub fn has(&self, p: &Panel) -> bool {
        self.dock.find_tab(p).is_some()
    }

    /// The tab shown in the focused leaf.
    pub fn focused(&mut self) -> Option<Panel> {
        self.dock.find_active_focused().map(|(_, t)| t.clone())
    }

    /// Bring a panel to the front and give it focus, adding it when it is not in the layout.
    pub fn show(&mut self, p: Panel) {
        if self.dock.find_tab(&p).is_none() {
            self.insert(p.clone());
        }
        if let Some(path) = self.dock.find_tab(&p) {
            let _ = self.dock.set_active_tab(path);
            self.dock.set_focused_node_and_surface(NodePath { surface: path.surface, node: path.node });
        }
    }

    /// Put a panel where it belongs: next to a panel of the same kind if one is open, else in the
    /// focused leaf, else in the first one (an empty layout gets it as its only tab).
    fn insert(&mut self, p: Panel) {
        let sibling = match &p {
            Panel::Addon(_) | Panel::Inspector | Panel::Notes => [Panel::Layers, Panel::Inspector, Panel::Notes].into_iter().find(|s| self.has(s)),
            Panel::Search | Panel::Library => Some(Panel::Library).filter(|s| self.has(s)),
            Panel::Jobs | Panel::Log | Panel::Settings => [Panel::Log, Panel::Jobs, Panel::Settings].into_iter().find(|s| self.has(s)),
            _ => None,
        };
        if let Some(path) = sibling.and_then(|s| self.dock.find_tab(&s)) {
            if let Ok(leaf) = self.dock.leaf_mut(NodePath { surface: path.surface, node: path.node }) {
                leaf.append_tab(p);
                return;
            }
        }
        if self.dock.main_surface().is_empty() {
            self.dock = DockState::new(vec![p]);
        } else if matches!(p, Panel::Jobs | Panel::Log) {
            let [_, _] = self.dock.main_surface_mut().split_below(NodeIndex::root(), 0.8, vec![p]);
        } else {
            self.dock.push_to_focused_leaf(p);
        }
    }

    /// Add a panel where it belongs without moving the focus.
    pub fn add(&mut self, p: Panel) {
        if !self.has(&p) {
            self.insert(p);
        }
    }

    pub fn close(&mut self, p: &Panel) {
        if let Some(path) = self.dock.find_tab(p) {
            self.dock.remove_tab(path);
        }
    }

    /// Tear a panel off into its own floating window.
    pub fn float(&mut self, p: &Panel, rect: egui::Rect) {
        if let Some(path) = self.dock.find_tab(p) {
            if path.surface == SurfaceIndex::main() && self.dock.main_surface().num_tabs() <= 1 {
                return; // the last docked tab stays docked
            }
            self.dock.detach_tab(path, rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip_and_unknown_ones_are_refused() {
        for p in Panel::CORE {
            assert_eq!(Panel::parse(&p.id(), |_| false), Some(p.clone()));
        }
        assert_eq!(Panel::parse("addon:counts", |a| a == "counts"), Some(Panel::Addon("counts".into())));
        assert_eq!(Panel::parse("addon:gone", |a| a == "counts"), None);
        assert_eq!(Panel::parse("no-such-panel", |_| true), None);
    }

    #[test]
    fn show_adds_and_focuses_close_removes() {
        let mut w = Workspace::new(presets::build("reading", &[]));
        assert!(!w.has(&Panel::Log));
        w.show(Panel::Log);
        assert!(w.has(&Panel::Log));
        assert_eq!(w.focused(), Some(Panel::Log));
        w.show(Panel::Addon("x".into()));
        assert_eq!(w.focused(), Some(Panel::Addon("x".into())));
        w.close(&Panel::Log);
        assert!(!w.has(&Panel::Log));
        let n = w.panels().len();
        w.float(&Panel::Inspector, egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(300.0, 200.0)));
        assert_eq!(w.panels().len(), n, "a floating tab is still in the layout");
        assert!(w.dock.iter_surfaces().count() >= 2);
    }

    #[test]
    fn closing_everything_then_showing_works() {
        let mut w = Workspace::new(presets::build("reading", &[]));
        for p in w.panels() {
            w.close(&p);
        }
        assert!(w.panels().is_empty());
        w.show(Panel::Viewer);
        assert_eq!(w.panels(), vec![Panel::Viewer]);
    }
}

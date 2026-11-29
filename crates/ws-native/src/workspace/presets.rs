//! The shipped layouts. Add-on panels join the side column of each preset.
use super::Panel;
use egui_dock::{DockState, NodeIndex};

pub const DEFAULT: &str = "reading";

/// Whether `name` is a shipped preset.
pub fn is_preset(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "reading" | "transcribing" | "comparing")
}

/// A preset by name (`reading`, `transcribing`, `comparing`; anything else is `reading`).
/// `addons` are the add-on ids whose panels to include.
pub fn build(name: &str, addons: &[String]) -> DockState<Panel> {
    let addon_tabs = || addons.iter().map(|a| Panel::Addon(a.clone())).collect::<Vec<_>>();
    let mut dock = DockState::new(vec![Panel::Viewer]);
    let s = dock.main_surface_mut();
    match name.to_ascii_lowercase().as_str() {
        "transcribing" => {
            // Page on the left, the text beside it, notes under the text, a narrow page list.
            let [viewer, _] = s.split_left(NodeIndex::root(), 0.16, vec![Panel::Library, Panel::Search]);
            let [_, text] = s.split_right(viewer, 0.55, vec![Panel::Transcription]);
            let mut lower = vec![Panel::Notes, Panel::Tags, Panel::Layers, Panel::Inspector];
            lower.extend(addon_tabs());
            s.split_below(text, 0.6, lower);
        }
        "comparing" => {
            // Page and text side by side, notes and findings next to them, details underneath.
            let [viewer, text] = s.split_right(NodeIndex::root(), 0.5, vec![Panel::Transcription]);
            let [_, notes] = s.split_right(text, 0.5, vec![Panel::Notes]);
            let mut lower = vec![Panel::Layers, Panel::Inspector, Panel::Library];
            lower.extend(addon_tabs());
            s.split_below(notes, 0.62, lower);
            s.split_below(viewer, 0.8, vec![Panel::Jobs, Panel::Log]);
        }
        _ => {
            // Reading: page list, the page large, layers and details at the side.
            let [viewer, _] = s.split_left(NodeIndex::root(), 0.15, vec![Panel::Library, Panel::Search]);
            let mut side = vec![Panel::Layers];
            side.extend(addon_tabs());
            let [_, right] = s.split_right(viewer, 0.78, side);
            s.split_below(right, 0.55, vec![Panel::Inspector, Panel::Notes, Panel::Tags, Panel::Items]);
        }
    }
    // The page has focus at start.
    if let Some(path) = dock.find_tab(&Panel::Viewer) {
        dock.set_focused_node_and_surface(egui_dock::NodePath { surface: path.surface, node: path.node });
    }
    dock
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_the_viewer_and_the_addons() {
        for name in ["reading", "transcribing", "comparing", "unknown"] {
            let d = build(name, &["counts".to_string()]);
            let tabs: Vec<Panel> = d.iter_all_tabs().map(|(_, t)| t.clone()).collect();
            assert!(tabs.contains(&Panel::Viewer), "{name}");
            assert!(tabs.contains(&Panel::Addon("counts".into())), "{name}");
            let mut sorted = tabs.clone();
            sorted.sort_by_key(|p| p.id());
            sorted.dedup();
            assert_eq!(sorted.len(), tabs.len(), "{name}: a panel appears once");
        }
        assert!(build("transcribing", &[]).iter_all_tabs().any(|(_, t)| *t == Panel::Transcription));
        assert!(is_preset("Reading") && !is_preset("mine"));
    }
}

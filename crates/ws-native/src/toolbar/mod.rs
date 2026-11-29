//! Toolbars generated from the command registry. Each one is a list of command ids (`-` is a
//! separator) on an edge of the window or floating. Items whose command does not apply to the
//! focused panel and selection are left out, so the bar follows what you are doing; items that
//! do not fit fold into an overflow menu. The list is edited in [`editor`] and saved with the
//! workspace.
pub mod editor;

use crate::commands::{Ctx, Registry};
use crate::theme::tokens;
use crate::widgets::icon_button;
use egui_phosphor::regular as ic;
use serde::{Deserialize, Serialize};

pub const SEPARATOR: &str = "-";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
    Float,
}

impl Edge {
    pub const ALL: [Edge; 5] = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right, Edge::Float];

    pub fn label(self) -> &'static str {
        match self {
            Edge::Top => "Top",
            Edge::Bottom => "Bottom",
            Edge::Left => "Left",
            Edge::Right => "Right",
            Edge::Float => "Floating",
        }
    }

    pub fn vertical(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolbarConf {
    pub id: String,
    pub name: String,
    pub edge: Edge,
    pub items: Vec<String>,
    #[serde(default = "yes")]
    pub visible: bool,
}

fn yes() -> bool {
    true
}

pub fn default_toolbars() -> Vec<ToolbarConf> {
    let items = [
        "library.add", "-", "page.prev", "page.goto", "page.next", "-", "view.fit", "view.actual", "view.zoom_out", "view.zoom_in", "view.mirror", "-", "layers.toggle_all", "layers.clear_selection", "-", "jobs.dismiss_finished", "log.clear", "log.copy", "-", "theme.toggle", "help.shortcuts", "palette.open",
    ];
    vec![ToolbarConf { id: "main".into(), name: "Main".into(), edge: Edge::Top, items: items.iter().map(|s| s.to_string()).collect(), visible: true }]
}

/// What a toolbar shows: the items that apply now, without leading, trailing or doubled
/// separators. Unknown ids (an add-on that is gone) are skipped and kept in the config.
pub fn shown<'a>(items: &'a [String], reg: &Registry, c: &Ctx) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for id in items {
        if id == SEPARATOR {
            if out.last().is_some_and(|l| *l != SEPARATOR) {
                out.push(SEPARATOR);
            }
        } else if reg.get(id).is_some_and(|cmd| cmd.applies(c)) {
            out.push(id);
        }
    }
    while out.last() == Some(&SEPARATOR) {
        out.pop();
    }
    out
}

/// How many of `items` fit in `room` (points) when each button takes `button` and a
/// separator `sep`, keeping `overflow` free for the overflow button when not all fit.
pub fn fit(items: &[&str], room: f32, button: f32, sep: f32, overflow: f32) -> usize {
    let size = |id: &str| if id == SEPARATOR { sep } else { button };
    let total: f32 = items.iter().map(|i| size(i)).sum();
    if total <= room {
        return items.len();
    }
    let mut used = 0.0;
    let mut n = 0;
    for i in items {
        if used + size(i) > room - overflow {
            break;
        }
        used += size(i);
        n += 1;
    }
    // Never end the visible part on a separator.
    while n > 0 && items[n - 1] == SEPARATOR {
        n -= 1;
    }
    n
}

/// What happened on a toolbar this frame.
#[derive(Default)]
pub struct Outcome {
    pub run: Vec<String>,
    pub customize: bool,
    pub move_to: Option<Edge>,
}

/// Draw one toolbar's items in `ui` (laid out along its edge).
pub fn draw(ui: &mut egui::Ui, bar: &ToolbarConf, reg: &Registry, c: &Ctx) -> Outcome {
    let t = tokens();
    let mut out = Outcome::default();
    let items = shown(&bar.items, reg, c);
    let vertical = bar.edge.vertical();
    let gap = ui.spacing().item_spacing.x;
    let button = t.size.control + gap;
    let sep = t.space.s2 + 1.0 + gap;
    let room = if vertical { ui.available_height() } else { ui.available_width() };
    let n = fit(&items, room, button, sep, button);
    let item = |ui: &mut egui::Ui, id: &str, out: &mut Outcome| {
        if id == SEPARATOR {
            ui.separator();
            return;
        }
        let Some(cmd) = reg.get(id) else { return };
        if icon_button(ui, cmd.icon, &cmd.label, &cmd.hint(), cmd.can_run(c), cmd.is_checked(c)).clicked() {
            out.run.push(cmd.id.clone());
        }
    };
    let body = |ui: &mut egui::Ui, out: &mut Outcome| {
        for id in &items[..n] {
            item(ui, id, out);
        }
        if n < items.len() {
            let r = ui.menu_button(egui::RichText::new(ic::DOTS_THREE).size(t.typ.title.size), |ui| {
                for id in items[n..].iter().filter(|i| **i != SEPARATOR) {
                    if let Some(cmd) = reg.get(id) {
                        let text = format!("{}  {}", cmd.icon, cmd.label);
                        let mut b = egui::Button::new(text).shortcut_text(cmd.shortcut_text());
                        if let Some(on) = cmd.is_checked(c) {
                            b = b.selected(on);
                        }
                        if ui.add_enabled(cmd.can_run(c), b).clicked() {
                            out.run.push(cmd.id.clone());
                            ui.close();
                        }
                    }
                }
            });
            r.response.on_hover_text("More").widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "More tools"));
        }
    };
    let resp = if vertical { ui.vertical_centered(|ui| body(ui, &mut out)).response } else { ui.horizontal_centered(|ui| body(ui, &mut out)).response };
    // Right-click on the bar: where it sits, and customising it.
    resp.interact(egui::Sense::click()).context_menu(|ui| {
        for e in Edge::ALL {
            if ui.add(egui::Button::new(format!("Dock {}", e.label().to_lowercase())).selected(bar.edge == e)).clicked() {
                out.move_to = Some(e);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(format!("{}  Customize toolbars…", ic::WRENCH)).clicked() {
            out.customize = true;
            ui.close();
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::core::core;
    use crate::workspace::Panel;

    #[test]
    fn only_items_that_apply_are_shown_and_separators_are_tidy() {
        let reg = Registry::new(core());
        let bar = &default_toolbars()[0];
        let none = shown(&bar.items, &reg, &Ctx::default());
        assert!(!none.contains(&"log.clear"), "log tools only with the log focused");
        assert!(none.first() != Some(&SEPARATOR) && none.last() != Some(&SEPARATOR));
        assert!(none.windows(2).all(|w| !(w[0] == SEPARATOR && w[1] == SEPARATOR)));
        let log = shown(&bar.items, &reg, &Ctx { focused: Some(Panel::Log), ..Default::default() });
        assert!(log.contains(&"log.clear") && log.contains(&"log.copy"));
        let items = ["addon:gone:x".to_string(), "view.fit".to_string()];
        let gone = shown(&items, &reg, &Ctx::default());
        assert_eq!(gone, vec!["view.fit"]);
    }

    #[test]
    fn overflow_keeps_room_for_the_more_button() {
        let items = ["a", "b", "-", "c", "d"];
        assert_eq!(fit(&items, 1000.0, 36.0, 17.0, 36.0), 5, "everything fits");
        // 4*36 + 17 = 161 needed; with 120 room and 36 for "more", 84 left: two buttons.
        assert_eq!(fit(&items, 120.0, 36.0, 17.0, 36.0), 2);
        // A cut right after a separator drops the separator too.
        assert_eq!(fit(&items, 36.0 * 2.0 + 17.0 + 36.0, 36.0, 17.0, 36.0), 2);
        assert_eq!(fit(&items, 10.0, 36.0, 17.0, 36.0), 0);
    }
}

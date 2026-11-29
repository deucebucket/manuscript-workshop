//! The menu bar and the context menus, generated from the command registry.
use crate::commands::{Command, Ctx, Group, Registry};
use egui_phosphor::regular as ic;

/// One menu entry for a command; returns whether it was chosen.
pub fn item(ui: &mut egui::Ui, cmd: &Command, c: &Ctx) -> bool {
    let icon = match cmd.is_checked(c) {
        Some(true) => ic::CHECK,
        Some(false) => " ",
        None => cmd.icon,
    };
    let mut label = format!("{icon}  {}", cmd.label);
    if let crate::commands::Origin::Addon(a) = &cmd.origin {
        label.push_str(&format!("  ({a})"));
    }
    let b = egui::Button::new(label).shortcut_text(cmd.shortcut_text());
    let r = ui.add_enabled(cmd.can_run(c), b);
    if r.clicked() {
        ui.close();
        return true;
    }
    false
}

fn group(ui: &mut egui::Ui, reg: &Registry, c: &Ctx, g: Group, run: &mut Vec<String>) {
    for cmd in reg.applicable(c).filter(|x| x.group == g) {
        if item(ui, cmd, c) {
            run.push(cmd.id.clone());
        }
    }
}

fn submenu(ui: &mut egui::Ui, reg: &Registry, c: &Ctx, g: Group, icon: &str, run: &mut Vec<String>) {
    if reg.applicable(c).any(|x| x.group == g) {
        ui.menu_button(format!("{icon}  {}", g.title()), |ui| group(ui, reg, c, g, run));
    }
}

/// The menu bar. Returns the commands chosen.
pub fn bar(ui: &mut egui::Ui, reg: &Registry, c: &Ctx) -> Vec<String> {
    let mut run = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        for g in [Group::File, Group::Page, Group::View, Group::Layers, Group::Filters, Group::Addons, Group::Help] {
            if !reg.applicable(c).any(|x| x.group == g) && g != Group::View {
                continue;
            }
            ui.menu_button(g.title(), |ui| {
                group(ui, reg, c, g, &mut run);
                if g == Group::View {
                    ui.separator();
                    submenu(ui, reg, c, Group::Panels, ic::SQUARES_FOUR, &mut run);
                    submenu(ui, reg, c, Group::Layout, ic::COLUMNS, &mut run);
                    submenu(ui, reg, c, Group::Theme, ic::CIRCLE_HALF, &mut run);
                }
            });
        }
    });
    run
}

/// A context menu with the commands that apply and are marked for `place`.
pub fn context(ui: &mut egui::Ui, reg: &Registry, c: &Ctx, place: u8) -> Vec<String> {
    let mut run = Vec::new();
    let mut last = None;
    for cmd in reg.applicable(c).filter(|x| x.places & place != 0) {
        if last.is_some_and(|g| g != cmd.group) {
            ui.separator();
        }
        last = Some(cmd.group);
        if item(ui, cmd, c) {
            run.push(cmd.id.clone());
        }
    }
    run
}

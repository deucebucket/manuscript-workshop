//! Modal dialogs: the command palette, the shortcut sheet and "Save layout as…".
pub mod palette;

use crate::commands::{Group, Registry};
use crate::theme::{palette as colours, tokens};
use egui::RichText;

/// The shortcut sheet (F1 or `?`), generated from the registry: every command that has a key.
pub fn shortcut_sheet(ctx: &egui::Context, open: &mut bool, reg: &Registry) {
    if !*open {
        return;
    }
    let t = tokens();
    let r = egui::Modal::new(egui::Id::new("shortcut-sheet")).show(ctx, |ui| {
        let p = colours(ui);
        ui.set_width(760.0_f32.min(ctx.content_rect().width() - 2.0 * t.space.s4));
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{}  Keyboard shortcuts", egui_phosphor::regular::KEYBOARD)).text_style(egui::TextStyle::Name("display".into())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    *open = false;
                }
            });
        });
        ui.weak("Everything else is in the command palette (Ctrl+K).");
        ui.add_space(t.space.s3);
        let groups: Vec<(Group, Vec<_>)> = Group::ALL.iter().map(|g| (*g, reg.all().iter().filter(|c| c.group == *g && !c.shortcuts.is_empty()).collect::<Vec<_>>())).filter(|(_, v)| !v.is_empty()).collect();
        egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.7).show(ui, |ui| {
            ui.columns(2, |cols| {
                for (n, (g, cmds)) in groups.iter().enumerate() {
                    let ui = &mut cols[n % 2];
                    crate::widgets::section(ui, g.title());
                    egui::Grid::new(("sheet", n)).num_columns(2).spacing([t.space.s4, t.space.s1]).show(ui, |ui| {
                        for c in cmds {
                            ui.label(&c.label);
                            let keys: Vec<String> = c.shortcuts.iter().map(|s| s.to_string()).collect();
                            ui.label(RichText::new(keys.join("  ·  ")).monospace().color(p.accent.color()));
                            ui.end_row();
                        }
                    });
                    ui.add_space(t.space.s3);
                }
            });
        });
    });
    if r.should_close() {
        *open = false;
    }
}

/// "Save layout as…": a name, refused when it is empty or a preset's.
#[derive(Default)]
pub struct SaveLayout {
    pub open: bool,
    pub name: String,
    focus: bool,
}

impl SaveLayout {
    pub fn start(&mut self) {
        *self = SaveLayout { open: true, name: String::new(), focus: true };
    }

    /// The name to save under, once confirmed.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<String> {
        if !self.open {
            return None;
        }
        let t = tokens();
        let mut out = None;
        let r = egui::Modal::new(egui::Id::new("save-layout")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(RichText::new("Save layout as").text_style(egui::TextStyle::Heading));
            ui.add_space(t.space.s2);
            let edit = ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("Layout name").desired_width(f32::INFINITY));
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Layout name"));
            if self.focus {
                edit.request_focus();
                self.focus = false;
            }
            let name = self.name.trim().to_string();
            let problem = if name.is_empty() {
                Some("Give it a name.")
            } else if crate::workspace::presets::is_preset(&name) {
                Some("That is the name of a built-in layout.")
            } else if name.chars().count() > 40 {
                Some("At most 40 characters.")
            } else {
                None
            };
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(t.space.s1);
            if let Some(why) = problem.filter(|_| !name.is_empty()) {
                ui.colored_label(colours(ui).danger.color(), why);
            }
            ui.add_space(t.space.s2);
            ui.horizontal(|ui| {
                if ui.add_enabled(problem.is_none(), egui::Button::new("Save")).clicked() || (enter && problem.is_none()) {
                    out = Some(name.clone());
                }
                if ui.button("Cancel").clicked() {
                    self.open = false;
                }
            });
        });
        if r.should_close() || out.is_some() {
            self.open = false;
        }
        out
    }
}

/// Another app already has this data directory open. Returns true when the person chose to
/// carry on here (the app quits on the other button).
pub fn other_instance(ctx: &egui::Context) -> bool {
    let t = tokens();
    let mut go_on = false;
    egui::Modal::new(egui::Id::new("other-instance")).show(ctx, |ui| {
        ui.set_width(420.0);
        let p = colours(ui);
        ui.label(RichText::new(format!("{}  The workshop is already open", egui_phosphor::regular::WARNING_CIRCLE)).text_style(egui::TextStyle::Heading).color(p.warning.color()));
        ui.add_space(t.space.s2);
        ui.add(egui::Label::new("Another window of this app is using the same library. Switch to it, or carry on here: both can read, but layouts and imports from two windows may overwrite each other.").wrap());
        ui.add_space(t.space.s4);
        ui.horizontal(|ui| {
            if ui.add(crate::widgets::primary(ui, "Quit this window")).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if ui.button("Carry on here").clicked() {
                go_on = true;
            }
        });
    });
    go_on
}

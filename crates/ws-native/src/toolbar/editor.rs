//! "Customize toolbars": add, remove and reorder items, move a bar to another edge or float it,
//! add and delete bars. Changes apply at once and are saved with the workspace.
use super::{default_toolbars, Edge, ToolbarConf, SEPARATOR};
use crate::commands::Registry;
use crate::theme::tokens;
use egui_phosphor::regular as ic;

#[derive(Default)]
pub struct Editor {
    pub open: bool,
    bar: usize,
    filter: String,
}

impl Editor {
    pub fn show(&mut self, ctx: &egui::Context, bars: &mut Vec<ToolbarConf>, reg: &Registry) {
        if !self.open {
            return;
        }
        let mut open = true;
        egui::Window::new("Customize toolbars").open(&mut open).default_width(520.0).collapsible(false).show(ctx, |ui| self.ui(ui, bars, reg));
        self.open = open;
    }

    fn ui(&mut self, ui: &mut egui::Ui, bars: &mut Vec<ToolbarConf>, reg: &Registry) {
        let t = tokens();
        if bars.is_empty() {
            *bars = default_toolbars();
        }
        self.bar = self.bar.min(bars.len() - 1);
        ui.horizontal(|ui| {
            egui::ComboBox::from_label("Toolbar").selected_text(bars[self.bar].name.clone()).show_ui(ui, |ui| {
                for (i, b) in bars.iter().enumerate() {
                    ui.selectable_value(&mut self.bar, i, &b.name);
                }
            });
            if ui.button(format!("{}  New toolbar", ic::PLUS)).clicked() {
                let n = bars.len() + 1;
                bars.push(ToolbarConf { id: format!("bar-{n}"), name: format!("Toolbar {n}"), edge: Edge::Float, items: vec![], visible: true });
                self.bar = bars.len() - 1;
            }
            if ui.button(format!("{}  Reset", ic::ARROW_COUNTER_CLOCKWISE)).on_hover_text("Back to the default toolbar").clicked() {
                *bars = default_toolbars();
                self.bar = 0;
            }
        });
        let bar = &mut bars[self.bar];
        ui.add_space(t.space.s2);
        egui::Grid::new("bar-props").num_columns(2).spacing([t.space.s3, t.space.s2]).show(ui, |ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut bar.name);
            ui.end_row();
            ui.label("Place");
            ui.horizontal(|ui| {
                for e in Edge::ALL {
                    ui.selectable_value(&mut bar.edge, e, e.label());
                }
            });
            ui.end_row();
            ui.label("Shown");
            ui.checkbox(&mut bar.visible, "");
            ui.end_row();
        });
        ui.add_space(t.space.s2);
        ui.columns(2, |cols| {
            crate::widgets::section(&mut cols[0], "On this toolbar");
            let mut action: Option<(usize, i32)> = None;
            egui::ScrollArea::vertical().id_salt("bar-items").max_height(320.0).show(&mut cols[0], |ui| {
                if bar.items.is_empty() {
                    ui.weak("Empty. Add commands from the list on the right.");
                }
                for (i, id) in bar.items.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button(ic::ARROW_UP).on_hover_text("Move up").clicked() {
                            action = Some((i, -1));
                        }
                        if ui.small_button(ic::ARROW_DOWN).on_hover_text("Move down").clicked() {
                            action = Some((i, 1));
                        }
                        if ui.small_button(ic::X).on_hover_text("Remove").clicked() {
                            action = Some((i, 0));
                        }
                        match (id.as_str(), reg.get(id)) {
                            (SEPARATOR, _) => ui.weak("— separator —"),
                            (_, Some(c)) => ui.label(format!("{}  {}", c.icon, c.label)),
                            (_, None) => ui.weak(format!("{id} (not available now)")),
                        };
                    });
                }
            });
            match action {
                Some((i, 0)) => {
                    bar.items.remove(i);
                }
                Some((i, d)) => {
                    let j = i as i32 + d;
                    if j >= 0 && (j as usize) < bar.items.len() {
                        bar.items.swap(i, j as usize);
                    }
                }
                None => {}
            }
            let ui = &mut cols[1];
            crate::widgets::section(ui, "Add");
            ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(format!("{}  Filter commands", ic::MAGNIFYING_GLASS)));
            if ui.button("Add separator").clicked() {
                bar.items.push(SEPARATOR.into());
            }
            let q = self.filter.trim().to_lowercase();
            let mut add = None;
            egui::ScrollArea::vertical().id_salt("bar-add").max_height(290.0).show(ui, |ui| {
                for c in reg.all().iter().filter(|c| !bar.items.contains(&c.id)).filter(|c| q.is_empty() || c.label.to_lowercase().contains(&q) || c.id.contains(&q)) {
                    if ui.add(egui::Button::new(format!("{}  {}", c.icon, c.label)).frame_when_inactive(false)).on_hover_text(format!("{} ({})", c.id, c.origin)).clicked() {
                        add = Some(c.id.clone());
                    }
                }
            });
            bar.items.extend(add);
        });
        if bar.id != "main" {
            ui.separator();
            if ui.button(format!("{}  Delete this toolbar", ic::TRASH)).clicked() {
                bars.remove(self.bar);
                self.bar = 0;
            }
        }
    }
}

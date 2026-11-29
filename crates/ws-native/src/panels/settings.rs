//! The Settings panel: appearance, workspace, memory budgets and performance details, and where
//! the web app and the workspace file are. Every switch here is also a command.
use crate::app::NativeApp;
use crate::theme::{palette, tokens, ThemePref};
use crate::widgets::section;
use egui::RichText;
use egui_phosphor::regular as ic;

fn mib(b: usize) -> String {
    format!("{:.0} MiB", b as f64 / 1048576.0)
}

impl NativeApp {
    pub(crate) fn settings_panel(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let mut run: Vec<&str> = Vec::new();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let p = palette(ui);
            section(ui, "Appearance");
            ui.horizontal(|ui| {
                for (pref, label, id) in [(ThemePref::System, "System", "theme.system"), (ThemePref::Light, "Light", "theme.light"), (ThemePref::Dark, "Dark", "theme.dark")] {
                    if ui.selectable_label(self.ui_state.theme == pref, label).clicked() {
                        run.push(id);
                    }
                }
            });
            let mut reduced = self.ui_state.reduced_motion;
            if ui.checkbox(&mut reduced, "Reduce motion").changed() {
                run.push("view.reduce_motion");
            }
            ui.add_space(t.space.s3);
            section(ui, "View tools");
            let tc = &mut self.tools.conf;
            ui.horizontal_wrapped(|ui| {
                ui.label("View toolbar");
                for pl in crate::viewtools::BarPlace::ALL {
                    if ui.selectable_label(tc.place == pl && tc.visible, pl.label()).clicked() {
                        tc.place = pl;
                        tc.visible = true;
                    }
                }
            });
            ui.checkbox(&mut tc.visible, "Show the view toolbar");
            ui.checkbox(&mut tc.auto_hide, "Hide it automatically while the pointer rests");
            ui.horizontal(|ui| {
                ui.label("Loupe");
                for z in [2.0, 3.0, 4.0, 6.0] {
                    if ui.selectable_label(tc.loupe_zoom == z, format!("{z}×")).clicked() {
                        tc.loupe_zoom = z;
                    }
                }
            });
            if self.filters.enabled() {
                let choices = self.filters.choices();
                let cur = self.filters.label(&self.tools.conf.open_filter);
                ui.horizontal(|ui| {
                    ui.label("Open pages with");
                    egui::ComboBox::from_id_salt("open-filter").selected_text(cur).show_ui(ui, |ui| {
                        for c in &choices {
                            let label = if c.id == ws_filters::RECOMMENDED { format!("{} (recommended)", c.label) } else { c.label.clone() };
                            if ui.selectable_label(self.tools.conf.open_filter == c.id, label).clicked() {
                                self.tools.conf.open_filter = c.id.clone();
                            }
                        }
                    });
                });
            }
            ui.add_space(t.space.s3);
            section(ui, "Workspace");
            ui.horizontal_wrapped(|ui| {
                for (id, label, icon) in crate::commands::core::PRESETS {
                    if ui.button(format!("{icon}  {label}")).clicked() {
                        run.push(match id {
                            "reading" => "layout.reading",
                            "transcribing" => "layout.transcribing",
                            _ => "layout.comparing",
                        });
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(format!("{}  Save layout as…", ic::FLOPPY_DISK)).clicked() {
                    run.push("layout.save_as");
                }
                if ui.button(format!("{}  Reset layout", ic::ARROW_COUNTER_CLOCKWISE)).clicked() {
                    run.push("layout.reset");
                }
                if ui.button(format!("{}  Customize toolbars…", ic::WRENCH)).clicked() {
                    run.push("toolbar.customize");
                }
            });
            ui.add_space(t.space.s3);
            section(ui, "Memory and performance");
            let (n, bytes, pending) = self.viewer.stats();
            egui::Grid::new("perf").num_columns(2).spacing([t.space.s3, t.space.s1]).show(ui, |ui| {
                let row = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.label(RichText::new(k).color(p.text_muted.color()));
                    ui.label(v);
                    ui.end_row();
                };
                row(ui, "GPU texture budget", format!("{} (config [native] gpu_budget_mb, or --gpu-budget-mb)", mib(self.opts.texture_budget)));
                row(ui, "Textures in use", format!("{n} tiles, {}", mib(bytes)));
                row(ui, "Tiles loading", pending.to_string());
                row(ui, "Tile cache in memory", mib(self.tiles.memory_bytes()));
            });
            let mut perf = self.ui_state.perf;
            if ui.checkbox(&mut perf, "Show performance details in the status bar").changed() {
                run.push("view.perf");
            }
            ui.add_space(t.space.s3);
            section(ui, "Where things are");
            egui::Grid::new("where").num_columns(2).spacing([t.space.s3, t.space.s1]).show(ui, |ui| {
                ui.label(RichText::new("Web app").color(p.text_muted.color()));
                ui.add(egui::Label::new(self.opts.web_url.clone().unwrap_or_else(|| "not configured".into())).selectable(true));
                ui.end_row();
                ui.label(RichText::new("Workspace file").color(p.text_muted.color()));
                let file = self.opts.ui_dir.as_ref().map_or_else(|| "not kept".to_string(), |d| d.join(crate::workspace::persist::FILE).display().to_string());
                ui.add(egui::Label::new(file).selectable(true).wrap());
                ui.end_row();
            });
        });
        self.queue.extend(run.into_iter().map(String::from));
    }
}

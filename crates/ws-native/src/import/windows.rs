//! The import windows and the jobs strip.
use super::*;

impl ImportUi {
    /// All windows: Add, drop offer, Add text, Remove.
    pub fn windows(&mut self, ctx: &egui::Context, current: Option<Current<'_>>) -> Vec<Event> {
        let mut events = Vec::new();
        if self.add.open {
            let mut open = true;
            let mut action = None;
            egui::Window::new("Add a manuscript").open(&mut open).default_width(640.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
                action = self.add.ui(ui);
            });
            if let Some(a) = action {
                self.do_add_action(a, &mut events);
            }
            self.add.open &= open;
        }
        if let (Some(path), Some(c)) = (self.text_offer.clone(), current) {
            let mut close = false;
            egui::Window::new("Add as text").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -60.0]).show(ctx, |ui| {
                ui.label(format!("Add {} as text to {}?", path.file_name().map_or_else(|| "this file".into(), |n| n.to_string_lossy()), c.title));
                ui.horizontal(|ui| {
                    if ui.button("Add as text to this manuscript").clicked() {
                        self.open_text(c, Some(path.clone()));
                        close = true;
                    }
                    if ui.button("Dismiss").clicked() {
                        close = true;
                    }
                });
            });
            if close {
                self.text_offer = None;
            }
        }
        self.text_window(ctx);
        self.remove_window(ctx);
        if let Some(n) = self.notice.clone() {
            let mut open = true;
            egui::Window::new("Note").open(&mut open).collapsible(false).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -10.0]).show(ctx, |ui| {
                let p = crate::theme::palette(ui);
                ui.colored_label(if n.starts_with("Removed") { p.success.color() } else { p.danger.color() }, n);
            });
            if !open {
                self.notice = None;
            }
        }
        events
    }

    fn text_window(&mut self, ctx: &egui::Context) {
        let Some(t) = self.text.as_mut() else { return };
        let mut open = true;
        let mut action = None;
        egui::Window::new("Add text").open(&mut open).default_width(560.0).show(ctx, |ui| action = t.ui(ui));
        match action {
            Some(TextAction::Pick) => self.bg.pick(Pick::TextFile),
            Some(TextAction::Preview) => {
                t.seq += 1;
                t.busy = true;
                t.result = None;
                if t.layer.is_empty() {
                    t.layer = texts::default_layer_name(&t.path);
                }
                self.bg.text_preview(t.seq, t.slug.clone(), t.path.clone());
            }
            Some(TextAction::Import) => {
                t.importing = true;
                t.result = None;
                self.bg.text_import(t.slug.clone(), t.path.clone(), t.layer.trim().to_string());
            }
            None => {}
        }
        if !open {
            self.text = None;
        }
    }

    fn remove_window(&mut self, ctx: &egui::Context) {
        let Some(r) = self.remove.as_mut() else { return };
        let mut open = true;
        let mut action = None;
        egui::Window::new("Remove manuscript").open(&mut open).collapsible(false).default_width(460.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| action = r.ui(ui));
        if let Some(RemoveAction::Confirm) = action {
            r.busy = true;
            r.error = None;
            self.bg.remove(r.slug.clone());
        }
        if !open {
            self.remove = None;
        }
    }

    /// The import jobs, newest first, for the Jobs panel. Returns false when there are none.
    pub fn jobs_list(&mut self, ui: &mut egui::Ui) -> bool {
        if self.board.is_empty() {
            return false;
        }
        let t = crate::theme::tokens();
        let p = crate::theme::palette(ui);
        let mut cancel = None;
        let mut dismiss = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for j in self.board.visible() {
                ui.push_id(j.id.0, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&j.title).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if j.state.is_finished() {
                                if ui.small_button("Dismiss").clicked() {
                                    dismiss = Some(j.id);
                                }
                            } else if ui.small_button("Cancel").clicked() {
                                cancel = Some(j.id);
                            }
                        });
                    });
                    ui.add(egui::ProgressBar::new(jobs::fraction(j)).desired_height(t.space.s2).text(egui::RichText::new(jobs::describe(j)).size(t.typ.caption.size)));
                    if let Some(e) = &j.error {
                        ui.colored_label(p.danger.color(), e);
                    }
                    for (page, why) in j.failed_pages.iter().take(3) {
                        ui.colored_label(p.warning.color(), format!("{page}: {why}"));
                    }
                    ui.add_space(t.space.s3);
                });
            }
        });
        if let Some(id) = cancel {
            ws_import::cancel(id);
            self.board.poll(true);
        }
        if let Some(id) = dismiss {
            self.board.dismiss(id);
        }
        true
    }

    pub fn dismiss_finished(&mut self) {
        self.board.dismiss_finished();
    }

    pub fn any_finished(&self) -> bool {
        self.board.any_finished_visible()
    }

    /// Progress of a running import of this manuscript, for the Library panel.
    pub fn progress_of(&self, slug: &str) -> Option<(f32, String)> {
        self.board.visible().into_iter().find(|j| j.slug == slug && !j.state.is_finished()).map(|j| (jobs::fraction(j), jobs::describe(j)))
    }

    /// (running jobs, mean progress) for the status bar.
    pub fn summary(&self) -> Option<(usize, f32)> {
        let running: Vec<_> = self.board.visible().into_iter().filter(|j| !j.state.is_finished()).collect();
        (!running.is_empty()).then(|| (running.len(), running.iter().map(|j| jobs::fraction(j)).sum::<f32>() / running.len() as f32))
    }
}

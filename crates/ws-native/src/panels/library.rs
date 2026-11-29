//! The Library panel: which manuscript, and its pages (a virtual list, so thousands of pages
//! cost nothing). Right-click a page for its commands.
use crate::app::NativeApp;
use crate::commands::place;
use crate::theme::{palette, tokens};
use crate::widgets::{empty_state, section};
use egui::RichText;
use egui_phosphor::regular as ic;

impl NativeApp {
    pub(crate) fn library_panel(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        if self.manuscripts.is_empty() {
            empty_state(ui, ic::BOOKS, "No manuscripts yet", "Add one with Ctrl+O: paste a link, search open collections, or drop a folder, zip, PDF or images on the window.");
            ui.vertical_centered(|ui| {
                ui.add_space(t.space.s3);
                if ui.button(format!("{}  Add manuscript…", ic::PLUS)).clicked() {
                    self.queue.push("library.add".into());
                }
            });
            return;
        }
        let names: Vec<String> = self.manuscripts.iter().map(|m| m.title.clone()).collect();
        let mut ms = self.ms;
        // Title row: the manuscript, switchable.
        egui::ComboBox::from_id_salt("manuscript")
            .width(ui.available_width())
            .height(400.0)
            .selected_text(RichText::new(names.get(ms).cloned().unwrap_or_default()).size(t.typ.title.size).strong())
            .show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut ms, i, n);
                }
            })
            .response
            .on_hover_text("Switch manuscript")
            .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, "Manuscript"));
        if ms != self.ms {
            self.select_manuscript(ms);
        }
        if let Some((fraction, text)) = self.manuscripts.get(self.ms).and_then(|m| self.import.progress_of(&m.slug)) {
            ui.add(egui::ProgressBar::new(fraction).desired_height(t.space.s1).text(RichText::new(text).size(t.typ.caption.size)));
        }
        section(ui, &format!("{} pages", self.pages.len()));
        if self.pages.is_empty() {
            empty_state(ui, ic::IMAGE, "No pages yet", "Pages appear here as an import adds them.");
            return;
        }
        let p = palette(ui);
        let row_h = t.space.s12 + t.space.s2;
        let mut clicked = None;
        let mut menu_row = None;
        let mut run = Vec::new();
        let scroll_to = self.scroll_pages.take();
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, self.pages.len(), |ui, range| {
            for i in range {
                let page = &self.pages[i];
                let selected = self.current == Some(i);
                let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h - t.space.s1), egui::Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, &page.label));
                let radius = egui::CornerRadius::same(t.radius.md);
                if selected {
                    ui.painter().rect_filled(rect, radius, p.selection.color());
                } else if r.hovered() {
                    ui.painter().rect_filled(rect, radius, p.hover.color());
                }
                if r.has_focus() {
                    ui.painter().rect_stroke(rect, radius, egui::Stroke::new(t.focus.width, p.focus.color()), egui::StrokeKind::Inside);
                }
                // Thumbnail (lazy), then the label and the page number.
                let slot = egui::Rect::from_min_size(rect.min + egui::vec2(t.space.s1, t.space.s1), egui::vec2(t.space.s10, rect.height() - t.space.s2));
                ui.painter().rect_filled(slot, egui::CornerRadius::same(t.radius.sm), p.sunken.color());
                if let Some(Some(tex)) = self.thumbs.get(&ctx, page) {
                    let size = tex.size_vec2();
                    let k = (slot.width() / size.x).min(slot.height() / size.y);
                    let img = egui::Rect::from_center_size(slot.center(), size * k);
                    ui.painter().image(tex.id(), img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
                let fg = if selected { p.focus.color() } else { p.text.color() };
                let x = slot.right() + t.space.s3;
                ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, &page.label, egui::FontId::proportional(t.typ.body.size), fg);
                ui.painter().text(rect.right_center() - egui::vec2(t.space.s2, 0.0), egui::Align2::RIGHT_CENTER, format!("{}", i + 1), egui::FontId::proportional(t.typ.caption.size), p.text_muted.color());
                if r.clicked() {
                    clicked = Some(i);
                }
                if scroll_to == Some(i) {
                    r.scroll_to_me(Some(egui::Align::Center));
                }
                r.context_menu(|ui| {
                    menu_row = Some(i);
                    run.extend(crate::menu::context(ui, &self.registry, &self.cmd_ctx, place::PAGES));
                });
            }
        });
        if let Some(i) = menu_row {
            self.pages_target = Some(i);
        }
        if let Some(i) = clicked {
            self.open_page(i);
        }
        self.queue.extend(run);
    }
}

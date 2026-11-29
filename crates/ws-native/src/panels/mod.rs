//! The panels (tabs) of the workspace. Each draws its own empty, loading and error states.
pub mod inspector;
mod library;
pub mod page_data;
pub(crate) mod records;
mod settings;
pub mod thumbs;

use crate::app::NativeApp;
use crate::applog::{self, Level};
use crate::theme::{palette, tokens};
use crate::widgets::empty_state;
use egui::RichText;
use egui_phosphor::regular as ic;

/// The Log panel's view state.
#[derive(Default)]
pub struct LogView {
    pub filter: String,
    lines: Vec<applog::Line>,
    seen: u64,
}

impl NativeApp {
    pub(crate) fn log_panel(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let p = palette(ui);
        let gen = applog::generation();
        if gen != self.log.seen || self.log.lines.is_empty() {
            (self.log.lines, self.log.seen) = applog::snapshot();
        }
        let edit = ui.add(egui::TextEdit::singleline(&mut self.log.filter).hint_text(format!("{}  Filter", ic::FUNNEL)).desired_width(f32::INFINITY));
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Filter the log"));
        ui.add_space(t.space.s1);
        if self.log.lines.is_empty() {
            empty_state(ui, ic::TERMINAL_WINDOW, "The log is empty", "Messages from imports, add-ons and the app appear here.");
            return;
        }
        let q = self.log.filter.to_lowercase();
        let shown: Vec<&applog::Line> = self.log.lines.iter().filter(|l| q.is_empty() || l.text.to_lowercase().contains(&q)).collect();
        let row_h = t.typ.mono.line;
        egui::ScrollArea::both().auto_shrink(false).stick_to_bottom(true).show_rows(ui, row_h, shown.len(), |ui, range| {
            for l in &shown[range] {
                let (icon, colour) = match l.level {
                    Level::Info => (ic::INFO, p.text_muted.color()),
                    Level::Warn => (ic::WARNING, p.warning.color()),
                    Level::Error => (ic::WARNING_CIRCLE, p.danger.color()),
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(l.clock()).monospace().color(p.text_muted.color()));
                    ui.label(RichText::new(icon).color(colour));
                    ui.add(egui::Label::new(RichText::new(&l.text).monospace()).selectable(true).extend());
                });
            }
        });
    }

    /// The log as plain text (for "Copy log").
    pub(crate) fn log_text(&self) -> String {
        applog::snapshot().0.iter().map(|l| format!("{} {:?} {}", l.clock(), l.level, l.text)).collect::<Vec<_>>().join("\n")
    }

    pub(crate) fn jobs_tab(&mut self, ui: &mut egui::Ui) {
        if !self.import.jobs_list(ui) {
            empty_state(ui, ic::LIST_CHECKS, "No imports running", "Imports you start show their progress here; you can browse a manuscript while it loads.");
        }
    }

    pub(crate) fn layers_panel(&mut self, ui: &mut egui::Ui) {
        if self.viewer.page().is_none() {
            empty_state(ui, ic::STACK, "No page open", "Overlay layers of the open page are listed here.");
            return;
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.overlays.panel(ui));
    }

    pub(crate) fn search_panel(&mut self, ui: &mut egui::Ui) {
        self.import.search_panel(ui);
    }

    pub(crate) fn addon_panel(&mut self, ui: &mut egui::Ui, id: &str) {
        self.addons.panel_ui(ui, id);
    }
}

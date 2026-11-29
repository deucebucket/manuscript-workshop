//! Drawing the tabs: `egui_dock` asks for a title and a body per panel; the bodies are the
//! panel functions of the app. Closing an add-on's tab is remembered.
use super::Panel;
use crate::app::NativeApp;
use crate::commands::place;
use crate::widgets::{empty_state, loading_state, panel_frame};
use eframe::egui_wgpu::RenderState;
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::TabViewer;
use egui_phosphor::regular as ic;

pub struct Tabs<'a> {
    pub app: &'a mut NativeApp,
    pub rs: Option<&'a RenderState>,
    /// Add-on names by id (tab titles).
    pub names: Vec<(String, String)>,
}

impl Tabs<'_> {
    fn viewer(&mut self, ui: &mut egui::Ui) {
        let app = &mut *self.app;
        app.viewer_rect = Some(ui.available_rect_before_wrap());
        if app.viewer.page().is_none() {
            ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, crate::theme::palette(ui).sunken.color());
            if app.building.is_some() {
                loading_state(ui, &app.status);
            } else if app.manuscripts.is_empty() {
                ui.add_space((ui.available_height() * 0.25).max(0.0));
                empty_state(ui, ic::BOOKS, "Add your first manuscript", "Paste a link to a IIIF manifest or a catalogue page, search open collections, or drop a folder, zip, PDF or images anywhere on this window.");
                ui.vertical_centered(|ui| {
                    ui.add_space(crate::theme::tokens().space.s4);
                    let add = ui.add(crate::widgets::primary(ui, &format!("{}  Add manuscript…   Ctrl+O", ic::PLUS)));
                    if add.clicked() {
                        app.queue.push("library.add".into());
                    }
                });
            } else {
                empty_state(ui, ic::IMAGE, "No page open", "Pick a page in the Library, or press Ctrl+G to go to one.");
            }
            return;
        }
        let ctx = ui.ctx().clone();
        let Some((response, placement)) = app.viewer.ui(ui) else { return };
        app.overlays.draw(ui, self.rs, &placement);
        crate::filters::overlay_ui(ui, &mut app.filters, placement.rect, app.viewer.split);
        if response.clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                app.overlays.click(&placement, at, ctx.pixels_per_point());
            }
        }
        // A new page is being prepared: say so over the old one.
        if app.building.is_some() {
            let r = placement.rect;
            let pill = egui::Rect::from_center_size(r.center_top() + egui::vec2(0.0, 32.0), egui::vec2(220.0, 32.0));
            let p = crate::theme::palette(ui);
            ui.painter().rect_filled(pill, egui::CornerRadius::same(16), p.overlay.color());
            ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, &app.status, egui::FontId::proportional(13.0), p.text.color());
        }
        let mut run = Vec::new();
        response.context_menu(|ui| run = crate::menu::context(ui, &app.registry, &app.cmd_ctx, place::VIEWER));
        app.queue.extend(run);
    }
}

impl TabViewer for Tabs<'_> {
    type Tab = Panel;

    fn title(&mut self, tab: &mut Panel) -> egui::WidgetText {
        let name = match &*tab {
            Panel::Addon(id) => self.names.iter().find(|(i, _)| i == id).map_or(id.clone(), |(_, n)| n.clone()),
            p => p.title().to_string(),
        };
        format!("{}  {name}", tab.icon()).into()
    }

    fn id(&mut self, tab: &mut Panel) -> egui::Id {
        egui::Id::new(("tab", tab.id()))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Panel) {
        if *tab == Panel::Viewer {
            self.viewer(ui);
            return;
        }
        let app = &mut *self.app;
        panel_frame().show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match tab {
                Panel::Library => app.library_panel(ui),
                Panel::Layers => app.layers_panel(ui),
                Panel::Transcription => app.transcription_panel(ui),
                Panel::Notes => app.notes_panel(ui),
                Panel::Inspector => app.inspector_panel(ui),
                Panel::Search => app.search_panel(ui),
                Panel::Jobs => app.jobs_tab(ui),
                Panel::Log => app.log_panel(ui),
                Panel::Settings => app.settings_panel(ui),
                Panel::Addon(id) => app.addon_panel(ui, id),
                Panel::Viewer => {}
            }
        });
    }

    fn on_close(&mut self, tab: &mut Panel) -> OnCloseResponse {
        if let Panel::Addon(a) = tab {
            if !self.app.ui_state.closed_addons.contains(a) {
                self.app.ui_state.closed_addons.push(a.clone());
            }
        }
        OnCloseResponse::Close
    }

    fn scroll_bars(&self, _tab: &Panel) -> [bool; 2] {
        [false, false]
    }

    fn clear_background(&self, tab: &Panel) -> bool {
        *tab != Panel::Viewer
    }
}

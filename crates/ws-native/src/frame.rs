//! One frame: take what background work finished, refresh the commands, handle shortcuts, then
//! draw the menu bar, toolbars, status bar, the dock and the dialogs, and run what was chosen.
use crate::app::NativeApp;
use crate::commands::core::{addon_command, dynamic, DynamicInputs};
use crate::dialogs::{palette::Chosen, shortcut_sheet};
use crate::import::Current;
use crate::theme::{palette, tokens};
use crate::toolbar::{self, Edge};
use crate::workspace::{tabs::Tabs, Panel};
use egui::RichText;
use egui_phosphor::regular as ic;
use std::hash::{Hash, Hasher};

impl NativeApp {
    /// Rebuild the dynamic commands when what they come from changed.
    fn refresh_commands(&mut self) {
        let d = DynamicInputs {
            layers: self.overlays.layers.iter().map(|l| l.layer.clone()).collect(),
            filters: self.filters.choices().into_iter().filter(|c| c.id != crate::filters::ORIGINAL).map(|c| (c.id, c.label)).collect(),
            addons: self.addons.list(),
            saved_layouts: self.ui_state.saved.keys().cloned().collect(),
            manuscripts: self.manuscripts.iter().map(|m| m.title.clone()).collect(),
        };
        let tools = self.addons.commands();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        d.hash(&mut h);
        for (a, c) in &tools {
            (a, &c.id, &c.label, &c.shortcut, &c.context).hash(&mut h);
        }
        let sig = h.finish();
        if sig == self.dyn_sig {
            return;
        }
        self.dyn_sig = sig;
        let mut extra = dynamic(&d);
        extra.extend(tools.iter().map(|(a, c)| addon_command(a, c)));
        self.registry.set_extra(extra);
        for d in &self.registry.dropped {
            crate::applog::warn(format!("add-on command {d}"));
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.palette.open || self.save_layout.open || self.sheet_open {
            if self.sheet_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.sheet_open = false;
            }
            return;
        }
        let typing = ctx.egui_wants_keyboard_input();
        // Escape leaves a view tool first (and clears what it drew).
        let tool_busy = self.tools.mode != crate::viewtools::Mode::None || self.tools.measure.is_some();
        if !typing && tool_busy && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.tools.cancel();
        }
        let pressed = ctx.input_mut(|i| self.registry.pressed(i, &self.cmd_ctx, typing));
        self.queue.extend(pressed);
    }

    fn toolbars(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let bars = self.ui_state.toolbars.clone();
        for (n, bar) in bars.iter().enumerate().filter(|(_, b)| b.visible) {
            let id = egui::Id::new(("toolbar", &bar.id));
            let frame = egui::Frame::NONE.fill(palette(ui).surface.color()).inner_margin(egui::Margin::symmetric(t.space.s2 as i8, t.space.s1 as i8));
            let mut out = toolbar::Outcome::default();
            let size = t.size.toolbar;
            let mut body = |ui: &mut egui::Ui| out = toolbar::draw(ui, bar, &self.registry, &self.cmd_ctx);
            match bar.edge {
                Edge::Top => {
                    egui::Panel::top(id).exact_size(size).frame(frame).show(ui, |ui| body(ui));
                }
                Edge::Bottom => {
                    egui::Panel::bottom(id).exact_size(size).frame(frame).show(ui, |ui| body(ui));
                }
                Edge::Left => {
                    egui::Panel::left(id).exact_size(size).resizable(false).frame(frame).show(ui, |ui| body(ui));
                }
                Edge::Right => {
                    egui::Panel::right(id).exact_size(size).resizable(false).frame(frame).show(ui, |ui| body(ui));
                }
                Edge::Float => {
                    let p = palette(ui);
                    let wframe = egui::Frame::window(ui.style()).fill(p.raised.color()).inner_margin(egui::Margin::same(t.space.s1 as i8));
                    egui::Window::new(&bar.name).id(id).title_bar(false).resizable(false).frame(wframe).default_pos(ui.ctx().content_rect().center_top() + egui::vec2(0.0, 96.0)).show(ui.ctx(), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(ic::DOTS_SIX_VERTICAL).color(p.text_muted.color())).on_hover_text("Drag to move");
                            ui.set_max_width(ui.ctx().content_rect().width() * 0.8);
                            body(ui);
                        });
                    });
                }
            }
            self.queue.extend(out.run);
            if out.customize {
                self.toolbar_editor.open = true;
            }
            if let Some(e) = out.move_to {
                self.ui_state.toolbars[n].edge = e;
            }
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let p = palette(ui);
        let frame = egui::Frame::NONE.fill(p.sunken.color()).inner_margin(egui::Margin::symmetric(t.space.s3 as i8, 0));
        egui::Panel::bottom("status").exact_size(t.size.statusbar).frame(frame).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let small = |s: String| RichText::new(s).size(t.typ.caption.size);
                match (self.viewer.page(), self.current) {
                    (Some(pg), Some(i)) => {
                        ui.label(small(format!("{}  {}", ic::IMAGE, pg.label)).color(p.text.color()));
                        ui.label(small(format!("· {} of {}", i + 1, self.pages.len())).color(p.text_muted.color()));
                    }
                    _ => {
                        ui.label(small("No page open".into()).color(p.text_muted.color()));
                    }
                }
                if let Some(Ok(d)) = &self.page_data.data {
                    let notes = d.annotations.iter().filter(|a| a.parent.is_none()).count();
                    if notes + d.findings.len() > 0 {
                        ui.separator();
                        let text = format!("{}  {}   {}  {}", ic::LIGHTBULB, d.findings.len(), ic::PUSH_PIN, notes);
                        if ui.link(small(text).color(p.text.color())).on_hover_text("Findings and notes of this page: show the Notes panel").clicked() {
                            self.ws.show(Panel::Notes);
                        }
                    }
                }
                if self.filters.active() && self.viewer.page().is_some() {
                    ui.separator();
                    let what = match &self.filters.compare {
                        Some(b) => format!("{}  {} | {}", ic::SQUARE_SPLIT_HORIZONTAL, self.filters.label(&self.filters.shown), self.filters.label(b)),
                        None => format!("{}  {}", ic::SLIDERS_HORIZONTAL, self.filters.label(&self.filters.shown)),
                    };
                    ui.label(small(what).color(p.text.color()));
                }
                if let Some(s) = self.filters.status() {
                    ui.separator();
                    if self.filters.rendering_now() {
                        ui.spinner();
                    }
                    ui.label(small(s).color(p.warning.color()));
                }
                if !self.status.is_empty() {
                    ui.separator();
                    ui.label(small(self.status.clone()).color(p.warning.color()));
                }
                if let Some((n, f)) = self.import.summary() {
                    ui.separator();
                    ui.spinner();
                    if ui.link(small(format!("{n} import(s) · {:.0}%", f * 100.0))).on_hover_text("Show the Jobs panel").clicked() {
                        self.ws.show(Panel::Jobs);
                    }
                }
                let pending = self.addons.pending().len();
                if pending > 0 {
                    ui.separator();
                    if ui.link(small(format!("{}  {pending} add-on(s) wait for approval", ic::SHIELD_CHECK)).color(p.warning.color())).clicked() {
                        self.queue.push("addons.review".into());
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.link(small(format!("{}  Ctrl+K", ic::COMMAND)).color(p.text_muted.color())).on_hover_text("Command palette").clicked() {
                        self.queue.push("palette.open".into());
                    }
                    if self.ui_state.perf {
                        ui.separator();
                        let (n, bytes, pending) = self.viewer.stats();
                        let view = self.viewer.timings().full_view.map_or("-".into(), |d| format!("{:.0} ms", d.as_secs_f64() * 1e3));
                        ui.label(small(format!("{}  view {view} · {n} tiles {:.0} MiB · {pending} loading", ic::GAUGE, bytes as f64 / 1048576.0)).color(p.text_muted.color()));
                    }
                });
            });
        });
    }

    fn dock(&mut self, ui: &mut egui::Ui, rs: Option<&eframe::egui_wgpu::RenderState>) {
        let names = self.addons.list();
        let mut dock = std::mem::replace(&mut self.ws.dock, egui_dock::DockState::new(Vec::new()));
        let style = crate::theme::dock::dock_style(ui.style());
        let mut tabs = Tabs { app: self, rs, names };
        egui::CentralPanel::no_frame().show(ui, |ui| {
            egui_dock::DockArea::new(&mut dock).id(egui::Id::new("workspace")).style(style).show_leaf_collapse_buttons(false).show_leaf_close_all_buttons(false).show_inside(ui, &mut tabs);
        });
        self.ws.dock = dock;
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let pages: Vec<String> = if self.palette.open { self.pages.iter().map(|p| p.label.clone()).collect() } else { Vec::new() };
        match self.palette.show(ctx, &self.registry, &self.cmd_ctx, &self.ui_state.recent, &pages) {
            Some(Chosen::Command(id)) => self.queue.push(id),
            Some(Chosen::Page(i)) => self.open_page(i),
            None => {}
        }
        shortcut_sheet(ctx, &mut self.sheet_open, &self.registry);
        let m = self.manuscripts.get(self.ms).map(|m| m.slug.clone());
        self.fonts.windows(ctx, m.as_deref());
        if self.other_instance && crate::dialogs::other_instance(ctx) {
            self.other_instance = false;
        }
        if let Some(name) = self.save_layout.show(ctx) {
            self.ui_state.saved.insert(name.clone(), crate::workspace::persist::to_saved(&self.ws.dock));
            crate::applog::info(format!("layout saved as {name}"));
            self.persist(true);
        }
        let mut bars = std::mem::take(&mut self.ui_state.toolbars);
        self.toolbar_editor.show(ctx, &mut bars, &self.registry);
        self.ui_state.toolbars = bars;
    }
}

impl eframe::App for NativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let rs = frame.wgpu_render_state().cloned();
        self.poll_build();
        self.sync_filters();
        if self.filters.rendering_now() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.addons.tick();
        if self.addons.watching() {
            // Rebuilt add-ons are picked up even while nobody touches the app.
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        self.page_data.poll();
        if self.fonts.poll() {
            ctx.request_repaint();
        }
        self.poll_crop(&ctx);
        self.sync_tools();
        match self.viewer.page().cloned() {
            Some(p) => {
                self.overlays.set_page(rs.as_ref(), &p.manuscript, &p.page);
                self.addons.set_page(&p.manuscript, &p.page);
                self.page_data.want(&ctx, &p.manuscript, &p.page, false);
            }
            None => self.page_data.clear(),
        }
        let events = self.import.poll(&ctx);
        self.import_events(events);
        if self.events.changed() {
            self.thumbs.retry_missing();
            self.refresh_library(true);
        }
        self.refresh_commands();
        self.cmd_ctx = self.command_ctx(ctx.theme() == egui::Theme::Dark);
        self.script_frame(&ctx);
        self.keys(&ctx);
        let t = tokens();
        let bar_frame = egui::Frame::NONE.fill(palette(ui).surface.color()).inner_margin(egui::Margin::symmetric(t.space.s2 as i8, t.space.s1 as i8));
        let chosen = egui::Panel::top("menu").frame(bar_frame).show(ui, |ui| crate::menu::bar(ui, &self.registry, &self.cmd_ctx)).inner;
        self.queue.extend(chosen);
        self.status_bar(ui);
        self.toolbars(ui);
        self.viewer_rect = None;
        self.dock(ui, rs.as_ref());
        if let Some(p) = self.float_pending.take() {
            if self.viewer_rect.is_some() {
                self.float_panel(&p, &ctx);
            } else {
                self.float_pending = Some(p);
            }
        }
        let cur = self.manuscripts.get(self.ms).map(|m| (m.slug.clone(), m.title.clone()));
        let cur = cur.as_ref().map(|(slug, title)| Current { slug, title });
        self.import.handle_drops(&ctx, cur);
        let events = self.import.windows(&ctx, cur);
        self.import_events(events);
        self.dialogs(&ctx);
        self.note_dialog(&ctx);
        self.run_queue(&ctx);
        self.persist(false);
        self.take_screenshot(&ctx);
        self.automate(&ctx);
    }

    fn on_exit(&mut self) {
        self.ui_state.layout = Some(crate::workspace::persist::to_saved(&self.ws.dock));
        self.saver.save_now(&self.ui_state);
    }
}

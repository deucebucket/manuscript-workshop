//! Running a command: the one place every menu item, toolbar button, context menu entry,
//! palette choice and shortcut ends up.
use super::{core::PRESETS, palette::remember, parse_addon_command};
use crate::app::NativeApp;
use crate::dialogs::palette::Mode;
use crate::import::Current;
use crate::theme::ThemePref;
use crate::viewtools::Mode as Tool;
use crate::workspace::{persist::from_saved, presets, Panel};

/// Recently used commands kept for the palette.
const RECENT: usize = 12;
/// Zoom step of the zoom commands.
const ZOOM_STEP: f64 = 1.25;

impl NativeApp {
    /// Run every queued command (after the frame is drawn).
    pub(crate) fn run_queue(&mut self, ctx: &egui::Context) {
        for id in std::mem::take(&mut self.queue) {
            self.run(&id, ctx);
        }
    }

    pub(crate) fn run(&mut self, id: &str, ctx: &egui::Context) {
        let Some(cmd) = self.registry.get(id) else {
            crate::applog::warn(format!("no such command: {id}"));
            return;
        };
        if !cmd.can_run(&self.cmd_ctx) {
            return;
        }
        if !matches!(id, "palette.open" | "help.shortcuts") {
            remember(&mut self.ui_state.recent, id, RECENT);
        }
        let current = self.manuscripts.get(self.ms).map(|m| (m.slug.clone(), m.title.clone()));
        let cur = current.as_ref().map(|(slug, title)| Current { slug, title });
        match id {
            "library.add" => self.import.open_add_window(),
            "library.add_text" => {
                if let Some(c) = cur {
                    self.import.open_add_text(c);
                }
            }
            "library.remove" => {
                if let Some(c) = cur {
                    self.import.open_remove_window(c);
                }
            }
            "app.quit" => {
                self.persist(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            "page.prev" => self.step(-1),
            "page.next" => self.step(1),
            "page.first" => self.open_page(0),
            "page.last" => self.open_page(self.pages.len().saturating_sub(1)),
            "page.goto" => {
                self.palette.open(Mode::Pages, "");
            }
            "page.open" => {
                if let Some(i) = self.pages_target.take().or(self.current) {
                    self.open_page(i);
                    self.ws.show(Panel::Viewer);
                }
            }
            "page.copy_ref" => {
                let target = self.pages_target.take().or(self.current).and_then(|i| self.pages.get(i));
                if let Some(p) = target {
                    ctx.copy_text(format!("{}/{}", p.manuscript, p.page));
                }
            }
            "page.refresh" => {
                if let Some(p) = self.viewer.page().cloned() {
                    self.page_data.want(ctx, &p.manuscript, &p.page, true);
                }
            }
            "view.fit" => self.viewer.fit(),
            "view.zoom_in" => self.viewer.zoom_by(ZOOM_STEP),
            "view.zoom_out" => self.viewer.zoom_by(1.0 / ZOOM_STEP),
            "view.actual" => self.viewer.actual_pixels(),
            "view.mirror" => self.tools.conf.orient.mirror = !self.tools.conf.orient.mirror,
            "view.rotate_left" => self.tools.conf.orient.rotate_by(-90.0),
            "view.rotate_right" => self.tools.conf.orient.rotate_by(90.0),
            "view.upside_down" => {
                let r = self.tools.conf.orient.rotation;
                self.tools.conf.orient.rotation = if r.abs() == 180.0 { 0.0 } else { 180.0 };
            }
            "view.rotate_reset" => self.tools.conf.orient.rotation = 0.0,
            "view.rotate_free" => self.tools.angle_open = !self.tools.angle_open,
            "view.flip_v" => self.tools.conf.orient.flip_v = !self.tools.conf.orient.flip_v,
            "view.invert" => self.tools.conf.invert = !self.tools.conf.invert,
            "view.loupe" => self.tools.loupe = !self.tools.loupe,
            "view.reset" => {
                self.tools.reset_view();
                self.tools.angle_open = false;
                self.filters.compare = None;
                self.filters.show(crate::filters::ORIGINAL);
            }
            "viewbar.toggle" => self.tools.conf.visible = !self.tools.conf.visible,
            "viewbar.auto_hide" => {
                self.tools.conf.auto_hide = !self.tools.conf.auto_hide;
                self.tools.conf.visible = true;
            }
            "tools.cone" => self.tools.cone = !self.tools.cone,
            "tools.measure" => self.tools.toggle_mode(Tool::Measure),
            "tools.lines" => self.tools.lines = !self.tools.lines,
            "tools.grid" => self.tools.grid = !self.tools.grid,
            "items.crop" => self.tools.toggle_mode(Tool::CropItem),
            "note.add" => self.tools.toggle_mode(Tool::PlaceNote),
            "chat.crop" => self.tools.toggle_mode(Tool::AskRegion),
            "chat.send_view" => {
                if let (Some(rect), Some(page)) = (self.viewer.last_placement(), self.viewer.page().cloned()) {
                    let b = rect.image_bbox(rect.rect);
                    let frac = [b[0] / rect.image[0], b[1] / rect.image[1], (b[2] - b[0]) / rect.image[0], (b[3] - b[1]) / rect.image[1]];
                    let look = crate::crop::Look { orient: self.tools.conf.orient, invert: self.tools.conf.invert, filter: self.filters.shown.clone() };
                    self.crop_job = Some(crate::crop::take_image(self.opts.library_dir.clone(), page, frac, look));
                    self.status = "Taking the view…".into();
                }
            }
            "text.over_image" => self.ui_state.text.over_image = !self.ui_state.text.over_image,
            "fonts.manage" => self.fonts.manager_open = true,
            "fonts.add" => {
                if let Some(m) = self.manuscripts.get(self.ms).map(|m| m.slug.clone()) {
                    self.fonts.pick(&m);
                }
            }
            "layers.toggle_all" => self.overlays.toggle_all(),
            "layers.clear_selection" => self.overlays.selection = None,
            "filter.next" => self.filters.step(1),
            "filter.prev" => self.filters.step(-1),
            "filter.original" => {
                self.filters.compare = None;
                self.filters.show(crate::filters::ORIGINAL);
            }
            "filter.compare" => self.filters.toggle_compare(),
            "filter.swap" => {
                if let Some(b) = self.filters.compare.clone() {
                    let a = self.filters.shown.clone();
                    self.filters.compare_pair(&b, &a);
                }
            }
            "view.close_panel" => {
                if let Some(p) = self.ws.focused() {
                    self.close_panel(&p);
                }
            }
            "view.float_panel" => {
                if let Some(p) = self.ws.focused() {
                    self.float_panel(&p, ctx);
                }
            }
            "layout.save_as" => self.save_layout.start(),
            "layout.reset" => self.apply_layout(presets::DEFAULT),
            "toolbar.customize" => self.toolbar_editor.open = true,
            "theme.toggle" => {
                let next = if self.cmd_ctx.dark { ThemePref::Light } else { ThemePref::Dark };
                self.set_theme(ctx, next, self.ui_state.reduced_motion);
            }
            "theme.system" => self.set_theme(ctx, ThemePref::System, self.ui_state.reduced_motion),
            "theme.light" => self.set_theme(ctx, ThemePref::Light, self.ui_state.reduced_motion),
            "theme.dark" => self.set_theme(ctx, ThemePref::Dark, self.ui_state.reduced_motion),
            "view.perf" => self.ui_state.perf = !self.ui_state.perf,
            "page.open_web" => {
                let target = self.pages_target.take().or(self.current).and_then(|i| self.pages.get(i));
                if let (Some(base), Some(p)) = (self.opts.web_url.as_deref(), target) {
                    ctx.open_url(egui::OpenUrl::new_tab(web_page_url(base, &p.manuscript, &p.page)));
                }
            }
            "view.reduce_motion" => self.set_theme(ctx, self.ui_state.theme, !self.ui_state.reduced_motion),
            "addons.review" => {
                if let Some(a) = self.addons.pending().into_iter().next() {
                    self.ws.show(Panel::Addon(a));
                }
            }
            "jobs.dismiss_finished" => self.import.dismiss_finished(),
            "log.clear" => crate::applog::clear(),
            "log.copy" => ctx.copy_text(self.log_text()),
            "palette.open" => self.palette.open(Mode::Commands, ""),
            "help.shortcuts" => self.sheet_open = true,
            _ => self.run_dynamic(id),
        }
        self.persist(true);
    }

    fn run_dynamic(&mut self, id: &str) {
        if let Some(rest) = id.strip_prefix("view.show.") {
            let known = |a: &str| self.addons.exists(a);
            if let Some(p) = Panel::parse(rest, known) {
                if let Panel::Addon(a) = &p {
                    self.ui_state.closed_addons.retain(|x| x != a);
                }
                self.ws.show(p);
            }
        } else if let Some(f) = id.strip_prefix("filter.show.") {
            self.filters.show(f);
        } else if let Some(l) = id.strip_prefix("layers.toggle.") {
            let on = self.overlays.is_on(l);
            self.overlays.prefs.entry(l.to_string()).or_insert((false, 0.85)).0 = !on;
        } else if let Some(name) = id.strip_prefix("layout.saved.") {
            self.apply_layout(name);
        } else if let Some(i) = id.strip_prefix("library.open.").and_then(|i| i.parse::<usize>().ok()) {
            if i < self.manuscripts.len() {
                self.select_manuscript(i);
            }
        } else if let Some(name) = id.strip_prefix("layout.").filter(|n| PRESETS.iter().any(|p| p.0 == *n)) {
            self.apply_layout(name);
        } else if let Some((addon, cmd)) = parse_addon_command(id) {
            let (addon, cmd) = (addon.to_string(), cmd.to_string());
            self.addons.invoke(&addon, &cmd);
        } else {
            crate::applog::warn(format!("command {id} has no action"));
        }
    }

    /// Switch to a preset or a saved layout.
    pub(crate) fn apply_layout(&mut self, name: &str) {
        let ids: Vec<String> = self.addons.list().into_iter().map(|(id, _)| id).filter(|id| !self.ui_state.closed_addons.contains(id)).collect();
        let saved = self.ui_state.saved.get(name).and_then(|d| from_saved(d, |a| self.addons.exists(a)));
        self.ws.dock = match saved {
            Some(d) if !presets::is_preset(name) => d,
            _ => presets::build(name, &ids),
        };
        crate::applog::info(format!("layout: {name}"));
    }

    pub(crate) fn close_panel(&mut self, p: &Panel) {
        if let Panel::Addon(a) = p {
            if !self.ui_state.closed_addons.contains(a) {
                self.ui_state.closed_addons.push(a.clone());
            }
        }
        self.ws.close(p);
    }

    pub(crate) fn float_panel(&mut self, p: &Panel, ctx: &egui::Context) {
        let area = self.viewer_rect.unwrap_or_else(|| ctx.content_rect());
        let size = egui::vec2(360.0_f32.min(area.width() * 0.6), 420.0_f32.min(area.height() * 0.8));
        let at = area.right_top() + egui::vec2(-size.x - 24.0, 24.0);
        self.ws.float(p, egui::Rect::from_min_size(at, size));
    }
}

/// The web app's address of a page (`#/m/<slug>/p/<page>`).
pub fn web_page_url(base: &str, manuscript: &str, page: &str) -> String {
    let enc = |s: &str| s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect::<String>();
    format!("{}/#/m/{}/p/{}", base.trim_end_matches('/'), enc(manuscript), enc(page))
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_urls_are_encoded() {
        assert_eq!(super::web_page_url("http://127.0.0.1:8460/", "a b", "p/1"), "http://127.0.0.1:8460/#/m/a%20b/p/p%2F1");
    }
}

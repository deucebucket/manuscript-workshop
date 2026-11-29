//! The view toolbar over the page: the items of `design/viewer-toolbar.json` (shared with the
//! web app) in that order, each running its command, plus the image filter picker. It floats
//! over the page by default (drag the grip to move it; it stays inside the page area) or docks
//! as a row above or below the page, and can hide itself while the pointer rests.
use crate::app::NativeApp;
use crate::theme::{palette, tokens};
use crate::viewtools::{clamp_pos, spec, BarPlace};
use egui::{Rect, RichText};
use egui_phosphor::regular as ic;

/// Ids of the items to show now, in spec order (`filter` for the picker): an item whose command
/// does not apply is left out, assistant items need an assistant and `lines` items need text
/// lines with positions.
pub fn shown_items(reg: &crate::commands::Registry, c: &crate::commands::Ctx, filters: bool) -> Vec<&'static str> {
    spec()
        .items
        .iter()
        .filter(|i| {
            if i.is_filter() {
                return filters;
            }
            if (i.assistant && !c.assistant) || (i.lines && !c.has_lines) {
                return false;
            }
            reg.get(&i.id).is_some_and(|cmd| cmd.applies(c))
        })
        .map(|i| i.id.as_str())
        .collect()
}

impl NativeApp {
    /// The items, laid out in `ui` (wrapping when narrow). Commands chosen go to the queue.
    fn bar_items(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let ids = shown_items(&self.registry, &self.cmd_ctx, self.filters.enabled());
        for id in ids {
            let item = spec().items.iter().find(|i| i.id == id).expect("from the spec");
            if item.is_filter() {
                self.filter_picker(ui, &item.tooltip);
                continue;
            }
            let Some(cmd) = self.registry.get(id) else { continue };
            let on = cmd.is_checked(&self.cmd_ctx).unwrap_or(false);
            let text = RichText::new(format!("{}  {}", cmd.icon, item.label)).size(t.typ.body.size);
            let r = ui.add_enabled(cmd.can_run(&self.cmd_ctx), egui::Button::selectable(on, text).min_size(egui::vec2(0.0, t.size.control)));
            let r = r.on_hover_text(&item.tooltip).on_disabled_hover_text(&item.tooltip);
            let name = cmd.label.clone();
            let enabled = cmd.can_run(&self.cmd_ctx);
            if cmd.checked.is_some() {
                r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, on, &name));
            } else {
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, &name));
            }
            if r.clicked() {
                self.queue.push(id.to_string());
            }
        }
        if self.tools.angle_open || self.tools.conf.orient.rotation % 90.0 != 0.0 {
            let mut deg = self.tools.conf.orient.rotation;
            let r = ui.add(egui::Slider::new(&mut deg, -180.0..=180.0).step_by(1.0).suffix("°").text("Angle")).on_hover_text("Rotation angle in degrees");
            if r.changed() {
                self.tools.conf.orient.rotation = crate::viewer::orient::norm_rot(deg);
            }
        }
    }

    /// The image filter picker (presets first, the recommended one marked) and the compare toggle.
    fn filter_picker(&mut self, ui: &mut egui::Ui, tooltip: &str) {
        let choices = self.filters.choices();
        let shown = self.filters.shown.clone();
        // the preset's own name, marked when it is the recommended one
        let label = |id: &str, l: &str| match spec().filter_presets.iter().find(|p| p.id == id) {
            Some(p) if p.recommended => format!("{} (recommended)", p.label),
            Some(p) => p.label.clone(),
            None => l.to_string(),
        };
        let mut chosen = None;
        let current = format!("{}  {}", ic::SLIDERS_HORIZONTAL, self.filters.label(&shown));
        let presets: Vec<&str> = spec().filter_presets.iter().map(|p| p.id.as_str()).collect();
        let r = egui::ComboBox::from_id_salt("viewbar-filter").selected_text(current).width(190.0).show_ui(ui, |ui| {
            let heading = |ui: &mut egui::Ui, s: &str| {
                ui.label(RichText::new(s).size(tokens().typ.caption.size).color(palette(ui).text_muted.color()));
            };
            if let Some(o) = choices.iter().find(|c| c.id == crate::filters::ORIGINAL) {
                if ui.selectable_label(shown == o.id, &o.label).clicked() {
                    chosen = Some(o.id.clone());
                }
            }
            let pre: Vec<_> = choices.iter().filter(|c| presets.contains(&c.id.as_str())).collect();
            if !pre.is_empty() {
                ui.separator();
                heading(ui, "Presets");
                for c in pre {
                    if ui.selectable_label(shown == c.id, label(&c.id, &c.label)).on_hover_text(self.filters.info(&c.id).unwrap_or_default()).clicked() {
                        chosen = Some(c.id.clone());
                    }
                }
            }
            let mut group = String::new();
            for c in choices.iter().filter(|c| c.id != crate::filters::ORIGINAL && !presets.contains(&c.id.as_str())) {
                if c.group != group {
                    group = c.group.clone();
                    ui.separator();
                }
                if ui.selectable_label(shown == c.id, &c.label).on_hover_text(self.filters.info(&c.id).unwrap_or_default()).clicked() {
                    chosen = Some(c.id.clone());
                }
            }
        });
        r.response.on_hover_text(tooltip);
        if let Some(id) = chosen {
            self.filters.show(&id);
        }
        let comparing = self.filters.compare.is_some();
        if ui.selectable_label(comparing, ic::SQUARE_SPLIT_HORIZONTAL).on_hover_text("Compare: two layers side by side with a divider (C)").clicked() {
            self.filters.toggle_compare();
        }
        if self.filters.rendering_now() {
            ui.spinner();
        }
        if self.filters.error.is_some() && ui.button("Retry").on_hover_text("Render the filters of this page again").clicked() {
            self.filters.retry();
        }
    }

    /// The grip: drag to move; its menu places the bar.
    fn bar_grip(&mut self, ui: &mut egui::Ui, view: Rect) {
        let p = palette(ui);
        let floating = self.tools.conf.place == BarPlace::Float;
        let g = ui.add(egui::Label::new(RichText::new(ic::DOTS_SIX_VERTICAL).size(tokens().typ.title.size).color(p.text_muted.color())).sense(egui::Sense::click_and_drag()));
        let g = g.on_hover_text(if floating { "Drag to move · right-click for placement" } else { "Right-click for placement" });
        if floating && g.dragged() {
            let d = g.drag_delta();
            let mut pos = self.tools.conf.pos.unwrap_or_else(|| self.default_bar_pos(view));
            pos[0] += d.x / view.width().max(1.0);
            pos[1] += d.y / view.height().max(1.0);
            self.tools.conf.pos = Some(clamp_pos(pos, [self.bar_size.x, self.bar_size.y], [view.width(), view.height()]));
        }
        if floating {
            g.clone().on_hover_cursor(egui::CursorIcon::Grab);
        }
        g.context_menu(|ui| {
            for pl in BarPlace::ALL {
                if ui.add(egui::Button::new(pl.label()).selected(self.tools.conf.place == pl)).clicked() {
                    self.tools.conf.place = pl;
                    ui.close();
                }
            }
            ui.separator();
            if ui.checkbox(&mut self.tools.conf.auto_hide, "Hide automatically").changed() {
                ui.close();
            }
            if ui.button("Reset position").clicked() {
                self.tools.conf.pos = None;
                ui.close();
            }
            if ui.button("Hide the view toolbar (Ctrl+Shift+V)").clicked() {
                self.tools.conf.visible = false;
                ui.close();
            }
        });
    }

    fn default_bar_pos(&self, view: Rect) -> [f32; 2] {
        let x = ((view.width() - self.bar_size.x) / 2.0 / view.width().max(1.0)).max(0.0);
        [x, 12.0 / view.height().max(1.0)]
    }

    /// The bar as a docked row (above or below the page): call before the viewer takes the rest.
    pub(crate) fn view_bar_row(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let view = ui.available_rect_before_wrap();
        let frame = egui::Frame::NONE.fill(palette(ui).surface.color()).inner_margin(egui::Margin::symmetric(t.space.s2 as i8, t.space.s1 as i8));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                self.bar_grip(ui, view);
                self.bar_items(ui);
            });
        });
    }

    /// The bar floating over the page `view`.
    pub(crate) fn view_bar_float(&mut self, ctx: &egui::Context, view: Rect) {
        let t = tokens();
        let now = ctx.input(|i| i.time);
        let (moved, over) = ctx.input(|i| (i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down(), i.pointer.hover_pos().is_some_and(|p| view.contains(p))));
        if (moved && over) || self.bar_hovered || !self.tools.conf.auto_hide {
            self.bar_active = now;
        }
        let idle = spec().auto_hide_ms as f64 / 1000.0;
        if self.tools.conf.auto_hide && now - self.bar_active > idle {
            return;
        }
        if self.tools.conf.auto_hide {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((idle - (now - self.bar_active)).max(0.05)));
        }
        let pos = clamp_pos(self.tools.conf.pos.unwrap_or_else(|| self.default_bar_pos(view)), [self.bar_size.x, self.bar_size.y], [view.width(), view.height()]);
        let at = view.min + egui::vec2(pos[0] * view.width(), pos[1] * view.height());
        let p = crate::theme::tokens().color.get(ctx.global_style().visuals.dark_mode);
        let frame = egui::Frame::NONE
            .fill(p.raised.color().gamma_multiply(0.96))
            .stroke(egui::Stroke::new(1.0, p.border.color()))
            .corner_radius(egui::CornerRadius::same(t.radius.lg))
            .inner_margin(egui::Margin::symmetric(t.space.s2 as i8, t.space.s1 as i8))
            .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: egui::Color32::from_black_alpha(110) });
        let r = egui::Area::new(egui::Id::new("view-bar")).order(egui::Order::Foreground).fixed_pos(at).constrain_to(view).show(ctx, |ui| {
            ui.set_max_width((view.width() - 16.0).max(120.0));
            frame.show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    self.bar_grip(ui, view);
                    self.bar_items(ui);
                });
            });
        });
        self.bar_size = r.response.rect.size();
        self.bar_hovered = r.response.contains_pointer() || ctx.any_popup_open();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{core::core, Ctx, Registry};

    #[test]
    fn the_bar_follows_the_spec_and_hides_what_does_not_apply() {
        let reg = Registry::new(core());
        let page = Ctx { page_open: true, ..Default::default() };
        let plain = shown_items(&reg, &page, true);
        let all: Vec<&str> = spec().items.iter().map(|i| i.id.as_str()).collect();
        // the shown items keep the spec's order
        let mut last = 0;
        for id in &plain {
            let i = all.iter().position(|x| x == id).unwrap();
            assert!(i >= last);
            last = i;
        }
        assert!(plain.contains(&"view.loupe") && plain.contains(&"filter") && plain.contains(&"view.reset"));
        assert!(!plain.contains(&"chat.crop") && !plain.contains(&"chat.send_view"), "no assistant, no assistant items");
        assert!(!plain.contains(&"tools.cone") && !plain.contains(&"tools.lines"), "no positioned lines, no line tools");
        let full = shown_items(&reg, &Ctx { assistant: true, has_lines: true, ..page.clone() }, false);
        assert!(full.contains(&"chat.crop") && full.contains(&"tools.cone") && full.contains(&"tools.lines"));
        assert!(!full.contains(&"filter"), "no picker without filters");
        assert_eq!(full.len(), all.len() - 1);
    }
}

//! Small shared widgets: icon buttons with an accessible name, and the empty, loading and error
//! states every panel uses.
use crate::theme::{palette, tokens};
use egui::{Align, Layout, Response, RichText, Ui, WidgetInfo, WidgetType};

/// A square icon button. `label` is its accessible name and tooltip (with `hint` appended).
pub fn icon_button(ui: &mut Ui, icon: &str, label: &str, hint: &str, enabled: bool, checked: Option<bool>) -> Response {
    let t = tokens();
    let side = t.size.control;
    let on = checked.unwrap_or(false);
    let button = egui::Button::new(RichText::new(icon).size(t.typ.title.size)).min_size(egui::vec2(side, side)).frame_when_inactive(on).selected(on);
    let r = ui.add_enabled(enabled, button);
    let r = r.on_hover_text(if hint.is_empty() { label.to_string() } else { hint.to_string() });
    let name = label.to_string();
    match checked {
        Some(c) => r.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, c, &name)),
        None => r.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, &name)),
    }
    r
}

fn centred(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let t = tokens();
    ui.add_space(t.space.s8);
    ui.with_layout(Layout::top_down(Align::Center), |ui| {
        ui.set_max_width(320.0_f32.min(ui.available_width()));
        add(ui);
    });
}

/// Nothing to show: an icon, a title and what to do about it.
pub fn empty_state(ui: &mut Ui, icon: &str, title: &str, hint: &str) {
    let p = palette(ui);
    let t = tokens();
    centred(ui, |ui| {
        ui.label(RichText::new(icon).size(t.typ.heading.size * 1.6).color(p.text_muted.color()));
        ui.add_space(t.space.s2);
        ui.label(RichText::new(title).size(t.typ.title.size).color(p.text.color()));
        if !hint.is_empty() {
            ui.add_space(t.space.s1);
            ui.add(egui::Label::new(RichText::new(hint).color(p.text_muted.color())).wrap());
        }
    });
}

/// Something is on its way.
pub fn loading_state(ui: &mut Ui, what: &str) {
    let t = tokens();
    centred(ui, |ui| {
        ui.spinner();
        ui.add_space(t.space.s2);
        ui.weak(what);
    });
}

/// Something went wrong; the message is selectable so it can be copied.
pub fn error_state(ui: &mut Ui, title: &str, message: &str) {
    let p = palette(ui);
    let t = tokens();
    centred(ui, |ui| {
        ui.label(RichText::new(egui_phosphor::regular::WARNING_CIRCLE).size(t.typ.heading.size * 1.6).color(p.danger.color()));
        ui.add_space(t.space.s2);
        ui.label(RichText::new(title).size(t.typ.title.size));
        ui.add_space(t.space.s1);
        ui.add(egui::Label::new(RichText::new(message).color(p.danger.color())).wrap().selectable(true));
    });
}

/// A small heading inside a panel.
pub fn section(ui: &mut Ui, text: &str) {
    let p = palette(ui);
    ui.add_space(tokens().space.s1);
    ui.label(RichText::new(text.to_uppercase()).size(tokens().typ.caption.size).color(p.text_muted.color()));
}

/// Padding inside a tab, on the grid.
pub fn panel_frame() -> egui::Frame {
    let s = tokens().space.s3 as i8;
    egui::Frame::NONE.inner_margin(egui::Margin::symmetric(s, s))
}

/// The main action of a form: accent fill, accent text colour.
pub fn primary(ui: &Ui, text: &str) -> egui::Button<'static> {
    let p = palette(ui);
    egui::Button::new(RichText::new(text.to_string()).color(p.on_accent.color())).fill(p.accent.color()).stroke(egui::Stroke::NONE)
}

/// An action that destroys something: danger text and outline, no fill.
pub fn destructive(ui: &Ui, text: &str) -> egui::Button<'static> {
    let p = palette(ui);
    egui::Button::new(RichText::new(format!("{}  {text}", egui_phosphor::regular::TRASH)).color(p.danger.color())).stroke(egui::Stroke::new(1.0, p.danger.color()))
}

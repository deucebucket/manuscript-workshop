//! Tokens to `egui::Style`: type scale, spacing on the 4 px grid, colour roles, radii, elevation,
//! a 2 px focus ring on whatever has keyboard focus, and motion (none under reduced motion).
use super::{Elevation, Hex, Tokens};
use egui::{epaint::Shadow, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle};

fn shadow(e: Elevation, colour: Hex) -> Shadow {
    let a = (e.alpha.clamp(0.0, 1.0) * 255.0) as u8;
    let c = colour.0;
    Shadow { offset: [0, e.y as i8], blur: e.blur as u8, spread: e.spread as u8, color: Color32::from_rgba_unmultiplied(c[0], c[1], c[2], a) }
}

pub fn style(t: &Tokens, dark: bool, reduced_motion: bool) -> egui::Style {
    let p = t.color.get(dark);
    let mut s = egui::Style { visuals: if dark { egui::Visuals::dark() } else { egui::Visuals::light() }, ..Default::default() };
    let ty = &t.typ;
    s.text_styles = [
        (TextStyle::Small, FontId::new(ty.caption.size, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(ty.body.size, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(ty.body.size, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(ty.title.size, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(ty.mono.size, FontFamily::Monospace)),
        (TextStyle::Name("display".into()), FontId::new(ty.heading.size, FontFamily::Proportional)),
    ]
    .into();

    let sp = &t.space;
    let m = |v: f32| v as i8;
    s.spacing.item_spacing = egui::vec2(sp.s2, sp.s1);
    s.spacing.button_padding = egui::vec2(sp.s2, sp.s1);
    s.spacing.window_margin = Margin::same(m(sp.s4));
    s.spacing.menu_margin = Margin::same(m(sp.s1 + sp.s1 / 2.0));
    s.spacing.indent = sp.s4;
    s.spacing.interact_size = egui::vec2(sp.s8 + sp.s2, t.size.control_sm);
    s.spacing.icon_width = t.size.icon;
    s.spacing.icon_width_inner = t.size.icon / 2.0;
    s.spacing.icon_spacing = sp.s2;
    s.spacing.menu_spacing = sp.s1;
    s.spacing.combo_height = 320.0;
    s.spacing.tooltip_width = 360.0;
    s.spacing.scroll = egui::style::ScrollStyle::thin();

    let v = &mut s.visuals;
    let r = &t.radius;
    v.panel_fill = p.surface.color();
    v.window_fill = p.raised.color();
    v.faint_bg_color = p.sunken.color();
    v.extreme_bg_color = p.sunken.color();
    v.text_edit_bg_color = Some(p.sunken.color());
    v.code_bg_color = p.sunken.color();
    v.hyperlink_color = p.accent.color();
    v.warn_fg_color = p.warning.color();
    v.error_fg_color = p.danger.color();
    v.weak_text_color = Some(p.text_muted.color());
    v.window_corner_radius = CornerRadius::same(r.lg);
    v.menu_corner_radius = CornerRadius::same(r.md);
    v.window_stroke = Stroke::new(1.0, p.border.color());
    v.window_shadow = shadow(t.elevation("3"), p.shadow);
    v.popup_shadow = shadow(t.elevation("2"), p.shadow);
    v.window_highlight_topmost = false;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = true;
    v.striped = false;
    v.slider_trailing_fill = true;
    v.interact_cursor = None;
    v.disabled_alpha = 0.5;
    v.selection.bg_fill = p.selection.color();
    // Text fields draw this stroke when focused, and selected labels use its colour for text.
    v.selection.stroke = Stroke::new(t.focus.width, p.focus.color());
    v.text_cursor.stroke = Stroke::new(t.focus.width, p.focus.color());
    v.text_cursor.blink = !reduced_motion;

    let text = p.text.color();
    let w = &mut v.widgets;
    let radius = CornerRadius::same(r.md);
    w.noninteractive.bg_fill = p.surface.color();
    w.noninteractive.weak_bg_fill = p.surface.color();
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border.color());
    w.noninteractive.fg_stroke = Stroke::new(1.0, text);
    w.noninteractive.corner_radius = radius;
    w.inactive.bg_fill = p.sunken.color();
    w.inactive.weak_bg_fill = p.raised.color();
    w.inactive.bg_stroke = Stroke::new(1.0, p.border.color());
    w.inactive.fg_stroke = Stroke::new(1.0, text);
    w.inactive.corner_radius = radius;
    w.hovered.bg_fill = p.hover.color();
    w.hovered.weak_bg_fill = p.hover.color();
    w.hovered.bg_stroke = Stroke::new(1.0, p.border_strong.color());
    w.hovered.fg_stroke = Stroke::new(1.5, text);
    w.hovered.corner_radius = radius;
    w.hovered.expansion = 0.0;
    // `active` is also the style of the widget with keyboard focus: the focus ring.
    w.active.bg_fill = p.hover.color();
    w.active.weak_bg_fill = p.hover.color();
    w.active.bg_stroke = Stroke::new(t.focus.width, p.focus.color());
    w.active.fg_stroke = Stroke::new(1.5, text);
    w.active.corner_radius = radius;
    w.active.expansion = 0.0;
    w.open.bg_fill = p.hover.color();
    w.open.weak_bg_fill = p.hover.color();
    w.open.bg_stroke = Stroke::new(1.0, p.border_strong.color());
    w.open.fg_stroke = Stroke::new(1.0, text);
    w.open.corner_radius = radius;

    s.animation_time = if reduced_motion { 0.0 } else { t.motion.fast / 1000.0 };
    s.scroll_animation = if reduced_motion { egui::style::ScrollAnimation::none() } else { egui::style::ScrollAnimation::duration(t.motion.normal / 1000.0) };
    s.explanation_tooltips = false;
    s.url_in_tooltip = true;
    s.always_scroll_the_only_direction = true;
    s
}

#[cfg(test)]
mod tests {
    use super::super::tokens;
    use super::*;

    #[test]
    fn styles_follow_the_tokens() {
        let t = tokens();
        let d = style(t, true, false);
        assert!(d.visuals.dark_mode);
        assert_eq!(d.visuals.panel_fill, t.color.dark.surface.color());
        assert_eq!(d.visuals.widgets.active.bg_stroke.width, t.focus.width, "focus ring");
        assert_eq!(d.spacing.item_spacing.x % 4.0, 0.0);
        let l = style(t, false, true);
        assert!(!l.visuals.dark_mode);
        assert_eq!(l.animation_time, 0.0, "reduced motion");
        assert!(!l.visuals.text_cursor.blink);
    }
}

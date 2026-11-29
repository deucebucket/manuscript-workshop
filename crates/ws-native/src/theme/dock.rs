//! Tokens to the dock's look: quiet tab bars, the focused tab marked with the accent, thin
//! separators that light up when grabbed, a visible keyboard focus on tabs.
use super::tokens;
use egui::{CornerRadius, Margin, Stroke};
use egui_dock::{OverlayType, Style, TabInteractionStyle};

pub fn dock_style(style: &egui::Style) -> Style {
    let t = tokens();
    let p = t.color.get(style.visuals.dark_mode);
    let mut s = Style::from_egui(style);
    let r = CornerRadius { nw: t.radius.md, ne: t.radius.md, sw: 0, se: 0 };
    s.dock_area_padding = None;
    s.main_surface_border_stroke = Stroke::NONE;
    s.main_surface_border_rounding = CornerRadius::ZERO;
    s.tab_bar.bg_fill = p.sunken.color();
    s.tab_bar.height = t.size.tab;
    s.tab_bar.hline_color = p.border.color();
    s.tab_bar.corner_radius = CornerRadius::ZERO;
    s.tab_bar.show_scroll_bar_on_overflow = false;
    s.tab_bar.inner_margin = Margin::symmetric(t.space.s1 as i8, 0);
    let tab = |bg: egui::Color32, text: egui::Color32, outline: egui::Color32| TabInteractionStyle { outline_color: outline, corner_radius: r, bg_fill: bg, text_color: text };
    s.tab.inactive = tab(p.sunken.color(), p.text_muted.color(), egui::Color32::TRANSPARENT);
    s.tab.hovered = tab(p.hover.color(), p.text.color(), egui::Color32::TRANSPARENT);
    s.tab.active = tab(p.surface.color(), p.text.color(), p.border.color());
    s.tab.focused = tab(p.surface.color(), p.text.color(), p.border.color());
    s.tab.inactive_with_kb_focus = tab(p.hover.color(), p.text.color(), p.focus.color());
    s.tab.active_with_kb_focus = tab(p.surface.color(), p.text.color(), p.focus.color());
    s.tab.focused_with_kb_focus = tab(p.surface.color(), p.text.color(), p.focus.color());
    s.tab.hline_below_active_tab_name = true;
    s.tab.spacing = t.space.s1;
    s.tab.minimum_width = Some(t.space.s8 * 2.0);
    s.tab.tab_body.bg_fill = p.surface.color();
    s.tab.tab_body.stroke = Stroke::NONE;
    s.tab.tab_body.inner_margin = Margin::ZERO;
    s.tab.tab_body.corner_radius = CornerRadius::ZERO;
    s.separator.width = 1.0;
    s.separator.extra_interact_width = t.space.s1;
    s.separator.color_idle = p.border.color();
    s.separator.color_hovered = p.border_strong.color();
    s.separator.color_dragged = p.focus.color();
    s.buttons.close_tab_color = p.text_muted.color();
    s.buttons.close_tab_active_color = p.text.color();
    s.buttons.close_tab_bg_fill = p.hover.color();
    s.overlay.selection_color = p.accent.color().gamma_multiply(0.25);
    s.overlay.button_color = p.accent.color();
    s.overlay.button_border_stroke = Stroke::new(1.0, p.border_strong.color());
    s.overlay.overlay_type = OverlayType::HighlightedAreas;
    s
}

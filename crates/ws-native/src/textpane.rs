//! The text pane: the page's transcription line by line, drawn in the manuscript's own font when
//! the layer asks for it and a font is loaded (the "overlay font", see `fontpack.rs`), with the
//! layer, alphabet and font pickers and each layer's source notes. Clicking a line selects it: a
//! line with a position on the image is shown there; one without starts "mark its position"
//! (drag a box on the page, saved as a new version of the layer). The same text can be drawn over
//! the page image, each line in its box ("Over image").
use crate::app::NativeApp;
use crate::panels::page_data::PageData;
use crate::theme::{palette, tokens};
use crate::viewtools::Mode;
use crate::widgets::empty_state;
use egui::RichText;
use egui_phosphor::regular as ic;
use serde::{Deserialize, Serialize};
use ws_core::{LineBox, TextLayer};

/// Layers named `alpha_<id>` are alternative alphabets (another carving of the same ink into
/// signs), each with a font variant of the same name.
pub const ALPHA_PREFIX: &str = "alpha_";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextConf {
    /// The layer chosen (by name); the first one when unset or gone.
    #[serde(default)]
    pub layer: Option<String>,
    /// An alphabet layer shown instead (empty: as transcribed).
    #[serde(default)]
    pub alphabet: String,
    /// Draw the text over the page, each line in its box.
    #[serde(default)]
    pub over_image: bool,
    #[serde(default = "default_opacity")]
    pub opacity: f32,
    /// Size of text in the manuscript font, in points.
    #[serde(default = "default_size")]
    pub size: f32,
    /// How text over the image fits its box.
    #[serde(default)]
    pub fit: Fit,
}

/// How a line of text over the image fits its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// Stretched or narrowed to run the box's width end to end (the default).
    #[default]
    Line,
    /// The font's own proportions, only made smaller when the line is wider than its box.
    Natural,
}

/// The narrowest and widest horizontal scale "fit to line" uses; beyond them the size changes
/// instead (narrower) or the line stays shorter than its box (wider), so letters never turn into
/// slivers or slabs.
pub const FIT_SCALE: (f32, f32) = (0.5, 2.5);

/// Font size (points) and horizontal scale for a line in a box of `box_w` x `box_h` points, when
/// the line is `width_per_pt` points wide per point of font size.
pub fn fit_line(width_per_pt: f32, box_w: f32, box_h: f32, fit: Fit) -> (f32, f32) {
    let size = (box_h * 0.78).clamp(5.0, 160.0);
    let w = width_per_pt * size;
    if w <= 0.0 || box_w <= 0.0 {
        return (size, 1.0);
    }
    let s = box_w / w;
    match fit {
        Fit::Natural if s < 1.0 => ((size * s).max(3.0), 1.0),
        Fit::Natural => (size, 1.0),
        Fit::Line if s < FIT_SCALE.0 => ((size * s / FIT_SCALE.0).max(3.0), FIT_SCALE.0),
        Fit::Line => (size, s.min(FIT_SCALE.1)),
    }
}

fn default_opacity() -> f32 {
    0.85
}
fn default_size() -> f32 {
    22.0
}

impl Default for TextConf {
    fn default() -> Self {
        TextConf { layer: None, alphabet: String::new(), over_image: false, opacity: default_opacity(), size: default_size(), fit: Fit::Line }
    }
}

/// The alphabet's name from its layer label ("Alphabet: Name" -> "Name").
pub fn alphabet_name(label: &str) -> &str {
    let l = label.trim();
    match l.get(..9) {
        Some(p) if p.eq_ignore_ascii_case("alphabet:") => l[9..].trim_start(),
        _ => l,
    }
}

pub fn is_alphabet(name: &str) -> bool {
    name.starts_with(ALPHA_PREFIX)
}

/// The layer the pane shows: the alphabet when chosen and on this page, else the chosen layer,
/// else the first ordinary one.
pub fn shown<'a>(d: &'a PageData, c: &TextConf) -> Option<(&'a str, &'a TextLayer)> {
    let find = |n: &str| d.texts.iter().find(|(x, _)| x == n).map(|(x, l)| (x.as_str(), l));
    if !c.alphabet.is_empty() {
        if let Some(a) = find(&c.alphabet) {
            return Some(a);
        }
    }
    c.layer.as_deref().filter(|l| !is_alphabet(l)).and_then(find).or_else(|| d.texts.iter().find(|(x, _)| !is_alphabet(x)).map(|(x, l)| (x.as_str(), l)))
}

/// A box given as image fractions, as a line box (rounded to 5 decimals).
pub fn line_box(b: [f64; 4]) -> LineBox {
    let r = |v: f64| (v * 1e5).round() / 1e5;
    let (x, y) = (r(b[0]).clamp(0.0, 1.0), r(b[1]).clamp(0.0, 1.0));
    LineBox { x, y, w: r(b[2]).clamp(0.0, 1.0 - x), h: r(b[3]).clamp(0.0, 1.0 - y) }
}

/// The layer with line `n`'s box set.
pub fn with_box(layer: &TextLayer, n: &str, b: LineBox) -> Result<TextLayer, String> {
    let mut l = layer.clone();
    let line = l.lines.iter_mut().find(|x| x.n == n).ok_or_else(|| format!("no line {n}"))?;
    line.r#box = Some(b);
    l.validate()?;
    Ok(l)
}

impl NativeApp {
    /// Write a line's position (a new version of its text layer).
    pub(crate) fn save_line_box(&mut self, layer: &str, n: &str, b: [f64; 4]) -> Result<(), String> {
        let Some(page) = self.viewer.page().cloned() else { return Err("no page open".into()) };
        let Some(Ok(d)) = &self.page_data.data else { return Err("the text is not loaded".into()) };
        let key = d.text_keys.get(layer).cloned().ok_or("no such layer")?;
        let current = d.texts.iter().find(|(x, _)| x == layer).map(|(_, l)| l.clone()).ok_or("no such layer")?;
        let next = with_box(&current, n, line_box(b))?;
        let body = serde_json::to_value(&next).map_err(|e| e.to_string())?;
        let w = ws_store::RecordWrite { collection: ws_core::COLLECTION_TEXT, manuscript: &page.manuscript, key: &key, page: Some(&page.page), body };
        self.store.put_record(&w, &self.opts.author).map_err(|e| e.to_string())?;
        crate::applog::info(format!("line {n} of {layer} placed on {}", page.label));
        let ctx = self.egui_ctx.clone();
        self.page_data.want(&ctx, &page.manuscript, &page.page, true);
        Ok(())
    }

    /// The text pane.
    pub(crate) fn transcription_panel(&mut self, ui: &mut egui::Ui) {
        let Some(page) = self.viewer.page().cloned() else {
            empty_state(ui, ic::IMAGE, "No page open", "Pick a page in the Library.");
            return;
        };
        let Some(d) = crate::panels::records::state(self, ui, "the text layers") else { return };
        let d = d.clone();
        if d.texts.is_empty() {
            empty_state(ui, ic::ARTICLE, "No text on this page", "Add a transcription with File › Add text to manuscript (Ctrl+Shift+T).");
            return;
        }
        let t = tokens();
        let p = palette(ui);
        // nothing below may widen the panel: long lines and the pickers wrap instead
        let visible = ui.clip_rect().max.x - ui.cursor().min.x - 4.0;
        ui.set_max_width(ui.available_width().min(visible).max(120.0));
        let m = page.manuscript.clone();
        let ordinary: Vec<&(String, TextLayer)> = d.texts.iter().filter(|(n, _)| !is_alphabet(n)).collect();
        let alphas: Vec<&(String, TextLayer)> = d.texts.iter().filter(|(n, _)| is_alphabet(n)).collect();
        let conf = &mut self.ui_state.text;
        // pickers
        ui.horizontal_wrapped(|ui| {
            if ordinary.len() > 1 {
                let cur = shown(&d, conf).map(|(n, _)| n.to_string()).unwrap_or_default();
                egui::ComboBox::from_id_salt("text-layer").selected_text(ordinary.iter().find(|(n, _)| *n == cur).map_or(cur.clone(), |(_, l)| l.label.clone())).show_ui(ui, |ui| {
                    for (n, l) in &ordinary {
                        if ui.selectable_label(cur == *n, &l.label).clicked() {
                            conf.layer = Some(n.clone());
                        }
                    }
                });
            }
            if !alphas.is_empty() {
                ui.label(RichText::new("Alphabet").color(p.text_muted.color()));
                let name = |n: &str| alphas.iter().find(|(x, _)| x == n).map_or_else(|| n.trim_start_matches(ALPHA_PREFIX).to_string(), |(_, l)| alphabet_name(&l.label).to_string());
                let sel = if conf.alphabet.is_empty() { "As transcribed".to_string() } else { name(&conf.alphabet) };
                egui::ComboBox::from_id_salt("text-alphabet").selected_text(sel).show_ui(ui, |ui| {
                    if ui.selectable_label(conf.alphabet.is_empty(), "As transcribed").clicked() {
                        conf.alphabet.clear();
                    }
                    for (n, l) in &alphas {
                        let r = ui.selectable_label(conf.alphabet == *n, alphabet_name(&l.label));
                        let r = match &l.note {
                            Some(note) => r.on_hover_text(note),
                            None => r,
                        };
                        if r.clicked() {
                            conf.alphabet = n.clone();
                        }
                    }
                });
            }
        });
        let conf = self.ui_state.text.clone();
        let Some((name, layer)) = shown(&d, &conf) else { return };
        let (name, layer) = (name.to_string(), layer.clone());
        // the font: an alphabet's own, else the manuscript's chosen one
        let font = if is_alphabet(&name) { self.fonts.alphabet_font(&m, &name) } else { self.fonts.current(&m) };
        let want_font = layer.font || is_alphabet(&name);
        let family = match (&font, want_font) {
            (Some(f), true) => self.fonts.family(ui.ctx(), &m, f),
            _ => None,
        };
        ui.horizontal_wrapped(|ui| {
            let fonts = self.fonts.text_fonts(&m);
            if want_font && !is_alphabet(&name) && fonts.len() > 1 {
                let cur = font.as_ref().map(|f| f.variant.clone()).unwrap_or_default();
                egui::ComboBox::from_id_salt("text-font").selected_text(font.as_ref().map_or("Font".into(), |f| f.name())).show_ui(ui, |ui| {
                    for f in &fonts {
                        if ui.selectable_label(cur == f.variant, f.name()).clicked() {
                            self.fonts.choice.insert(m.clone(), f.variant.clone());
                        }
                    }
                });
            } else if let Some(f) = font.as_ref().filter(|_| want_font) {
                ui.label(RichText::new(format!("{}  {}", ic::TEXT_AA, f.name())).size(t.typ.caption.size).color(p.text_muted.color()));
            }
            match self.fonts.adding().map(|a| (a.name.clone(), a.started.elapsed().as_secs())) {
                Some((name, secs)) => {
                    ui.spinner();
                    ui.label(RichText::new(format!("Checking {name}… {secs} s")).size(t.typ.caption.size).color(p.text_muted.color()));
                    if ui.button("Cancel").on_hover_text("Stop checking this font; nothing is added").clicked() {
                        self.fonts.cancel_add();
                    }
                }
                None => {
                    if ui.button(format!("{}  Add font…", ic::PLUS)).on_hover_text("Load a TTF, OTF or WOFF font for this manuscript's script").clicked() {
                        self.fonts.pick(&m);
                    }
                }
            }
            if let Some(f) = font.as_ref().filter(|_| want_font) {
                let broken = self.fonts.problem(&m, f).is_some();
                let label = if broken { format!("{}  Remove this font", ic::TRASH) } else { format!("{}  Remove", ic::TRASH) };
                if ui.button(label).on_hover_text(format!("Remove the font \"{}\" from this manuscript (the text shows in the app's font again)", f.name())).clicked() {
                    self.fonts.message = Some(self.fonts.remove(&m, &f.variant));
                }
            }
        });
        // the display controls on their own row, the sliders sized to the panel so nothing overflows it
        let has_boxes = layer.lines.iter().any(|l| l.r#box.is_some());
        let room = ui.available_width();
        let conf = &mut self.ui_state.text;
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = ((room - 150.0) / 2.0 - 40.0).clamp(40.0, 140.0);
            ui.add_enabled_ui(has_boxes, |ui| {
                ui.toggle_value(&mut conf.over_image, format!("{}  Over image", ic::STACK)).on_hover_text("Draw the text over the page, each line in its box").on_disabled_hover_text("This layer has no line positions on this page");
            });
            if conf.over_image && has_boxes {
                let mut fit = conf.fit == Fit::Line;
                if ui.toggle_value(&mut fit, "Fit to line").on_hover_text("On: each line runs the width of its box. Off: the font's natural size").changed() {
                    conf.fit = if fit { Fit::Line } else { Fit::Natural };
                }
                ui.add(egui::Slider::new(&mut conf.opacity, 0.1..=1.0).show_value(false)).on_hover_text("Opacity of the text over the image");
            }
            if family.is_some() {
                ui.add(egui::Slider::new(&mut conf.size, 12.0..=48.0).show_value(false).text(ic::TEXT_AA)).on_hover_text("Size of the text in the manuscript font");
            }
        });
        if let Some(Ok(msg)) | Some(Err(msg)) = self.fonts.message.as_ref() {
            ui.label(RichText::new(msg).size(t.typ.caption.size).color(p.text_muted.color()));
        }
        // caption and source notes
        let mut caption = layer.label.clone();
        if want_font && family.is_none() {
            caption.push_str(match &font {
                Some(f) if self.fonts.problem(&m, f).is_some() => " (the manuscript font could not be loaded; showing the code points)",
                Some(_) => "",
                None => " (no manuscript font loaded; showing the code points)",
            });
        }
        if !layer.lines.iter().any(|l| l.r#box.is_some()) {
            caption.push_str(" · no line positions yet: click a line, then drag its box on the page");
        }
        ui.label(RichText::new(caption).size(t.typ.caption.size).color(p.text_muted.color()));
        if !conf.alphabet.is_empty() && name != conf.alphabet {
            ui.label(RichText::new("This alphabet does not cover this page; showing the ordinary transcription.").size(t.typ.caption.size).color(p.warning.color()));
        }
        if let Some(note) = &layer.note {
            ui.label(RichText::new(note).size(t.typ.caption.size).color(p.warning.color()));
        }
        if let Some(f) = font.as_ref().and_then(|f| self.fonts.problem(&m, f).map(|e| (f.name(), e))) {
            ui.label(RichText::new(format!("{}: {}", f.0, f.1)).size(t.typ.caption.size).color(p.warning.color()));
        }
        ui.separator();
        let selected = self.tools.line.clone();
        let marking = match &self.tools.mode {
            Mode::MarkLine(l, n) => Some((l.clone(), n.clone())),
            _ => None,
        };
        let mut clicked: Option<(String, bool)> = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for line in &layer.lines {
                let on = selected.as_ref().is_some_and(|(l, n)| *l == name && *n == line.n);
                let mark = marking.as_ref().is_some_and(|(l, n)| *l == name && *n == line.n);
                // the line number and the line in one wrapped paragraph, so long lines wrap in the pane
                let mut job = egui::text::LayoutJob::default();
                let muted = egui::TextFormat { font_id: egui::FontId::proportional(t.typ.caption.size), color: p.text_muted.color(), valign: egui::Align::Center, ..Default::default() };
                job.append(&format!("{}  ", line.n), 0.0, muted);
                let font_id = match &family {
                    Some(fam) => egui::FontId::new(self.fonts.clamp_size(fam, conf.size.clamp(12.0, 48.0), ui.ctx().pixels_per_point()), fam.clone()),
                    None => egui::FontId::monospace(t.typ.body.size),
                };
                job.append(&line.text, 0.0, egui::TextFormat { font_id, color: p.text.color(), italics: line.r#box.is_none(), ..Default::default() });
                let fill = if on || mark { p.accent.color().gamma_multiply(0.28) } else { egui::Color32::TRANSPARENT };
                let w = (ui.available_width().min(ui.clip_rect().max.x - ui.cursor().min.x) - 16.0).max(40.0);
                job.wrap.max_width = w;
                let r = egui::Frame::NONE.fill(fill).corner_radius(egui::CornerRadius::same(t.radius.sm)).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                    ui.set_width(w);
                    ui.add(egui::Label::new(job).wrap().sense(egui::Sense::click()))
                });
                let resp = r.inner.on_hover_text(if line.r#box.is_some() { "Show this line on the page" } else { "Mark this line's position: then drag a box on the page" });
                if resp.clicked() {
                    clicked = Some((line.n.clone(), line.r#box.is_some()));
                }
                if on && self.scroll_line {
                    resp.scroll_to_me(Some(egui::Align::Center));
                }
            }
        });
        self.scroll_line = false;
        if let Some((n, has_box)) = clicked {
            self.tools.line = Some((name.clone(), n.clone()));
            if has_box {
                if let Some(b) = layer.lines.iter().find(|l| l.n == n).and_then(|l| l.r#box) {
                    self.viewer.show_region([b.x, b.y, b.w, b.h]);
                }
                if matches!(self.tools.mode, Mode::MarkLine(..)) {
                    self.tools.mode = Mode::None;
                }
            } else {
                self.tools.mode = Mode::MarkLine(name.clone(), n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ws_core::TextLine;

    fn layer(label: &str, lines: &[(&str, &str)]) -> TextLayer {
        TextLayer { label: label.into(), font: true, note: None, lines: lines.iter().map(|(n, t)| TextLine { n: n.to_string(), text: t.to_string(), r#box: None, glyphs: None, conf: None, flags: vec![] }).collect() }
    }

    #[test]
    fn the_pane_picks_the_alphabet_then_the_chosen_then_the_first_layer() {
        let d = PageData { texts: vec![("alpha_b".into(), layer("Alphabet: B", &[("1", "x")])), ("reading".into(), layer("Reading", &[("1", "a")])), ("second".into(), layer("Second", &[]))], ..Default::default() };
        let mut c = TextConf::default();
        assert_eq!(shown(&d, &c).unwrap().0, "reading", "the first ordinary layer, never an alphabet");
        c.layer = Some("second".into());
        assert_eq!(shown(&d, &c).unwrap().0, "second");
        c.alphabet = "alpha_b".into();
        assert_eq!(shown(&d, &c).unwrap().0, "alpha_b");
        c.alphabet = "alpha_gone".into();
        assert_eq!(shown(&d, &c).unwrap().0, "second", "an alphabet not on this page falls back");
        assert_eq!(alphabet_name("Alphabet: Plain one"), "Plain one");
        assert_eq!(alphabet_name("Other"), "Other");
    }

    #[test]
    fn fit_to_line_spans_the_box_within_limits() {
        // a line 4 points wide per point of size, in a 300 x 20 box: size 15.6, natural width 62.4
        let (size, sx) = fit_line(4.0, 300.0, 20.0, Fit::Line);
        assert!((size - 15.6).abs() < 1e-3);
        assert!((4.0 * size * sx - 300.0).abs() > 1.0 && sx == FIT_SCALE.1, "too short to stretch all the way: capped at {sx}");
        let (size, sx) = fit_line(10.0, 300.0, 20.0, Fit::Line);
        assert!((10.0 * size * sx - 300.0).abs() < 1e-3, "spans the box exactly: {sx}");
        // much too wide: narrowed to the limit, then made smaller
        let (size, sx) = fit_line(60.0, 300.0, 20.0, Fit::Line);
        assert_eq!(sx, FIT_SCALE.0);
        assert!((60.0 * size * sx - 300.0).abs() < 1e-3 && size < 15.6);
        // natural: never stretched, only shrunk to fit
        let (size, sx) = fit_line(10.0, 300.0, 20.0, Fit::Natural);
        assert!((size - 15.6).abs() < 1e-3 && sx == 1.0);
        let (size, sx) = fit_line(60.0, 300.0, 20.0, Fit::Natural);
        assert!(sx == 1.0 && (60.0 * size - 300.0).abs() < 1e-3);
        assert_eq!(fit_line(0.0, 300.0, 20.0, Fit::Line).1, 1.0);
        let c: TextConf = serde_json::from_str("{}").unwrap();
        assert_eq!(c.fit, Fit::Line, "fit to line is the default");
    }

    #[test]
    fn marking_a_line_writes_a_valid_box() {
        let l = layer("Reading", &[("1", "a"), ("2", "b")]);
        let b = line_box([0.1, 0.2, 0.95, 0.3]);
        assert!((b.x + b.w - 1.0).abs() < 1e-9, "clipped to the page");
        let next = with_box(&l, "2", b).unwrap();
        assert!(next.lines[1].r#box.is_some() && next.lines[0].r#box.is_none());
        assert!(with_box(&l, "9", b).is_err());
        let c: TextConf = serde_json::from_str("{}").unwrap();
        assert_eq!(c, TextConf::default());
    }
}

//! What the view tools draw on the page and do with the pointer: the grid, the text-line boxes,
//! the transcription over the image, the context cone, the measuring line, the boxes dragged to
//! crop an item, ask the assistant or mark a line, and placing notes and tags. Everything is
//! drawn through the viewer's placement, so it stays on the parchment through zoom, rotation,
//! mirror and flip.
use crate::app::NativeApp;
use crate::theme::{palette, tokens};
use crate::viewer::Placement;
use crate::viewtools::{Drag, Measure, Mode};
use egui::{pos2, Color32, Pos2, Stroke};
use ws_core::TextLayer;

/// A pointer state played by a script: where, and whether the drag starts or ends this frame.
#[derive(Debug, Clone, Copy)]
pub struct ScriptPointer {
    pub at: Pos2,
    pub start: bool,
    pub stop: bool,
}

/// The line under a page point and the words in the context cone: the words to the left on the
/// same line (up to 0.18 of the page width) and those in a 45° cone above (up to 0.22 of the
/// page height). `at` and the line boxes are page fractions. At most 18 words, nearest last.
pub fn cone_words(layer: &TextLayer, at: [f64; 2]) -> (Option<String>, Vec<String>) {
    let mut line = None;
    let mut words = Vec::new();
    for l in &layer.lines {
        let Some(b) = &l.r#box else { continue };
        if at[1] >= b.y && at[1] <= b.y + b.h {
            line = Some(format!("{}: {}", l.n, l.text.chars().take(48).collect::<String>()));
        }
        let dy = at[1] - (b.y + b.h / 2.0);
        if !(-0.015..=0.22).contains(&dy) {
            continue;
        }
        let ws: Vec<&str> = l.text.split(|c: char| c == '.' || c.is_whitespace()).filter(|w| !w.is_empty()).collect();
        let step = b.w / ws.len().max(1) as f64;
        for (i, w) in ws.iter().enumerate() {
            let dx = b.x + (i as f64 + 0.5) * step - at[0];
            let left = dy.abs() < 0.025 && (-0.18..0.0).contains(&dx);
            let up = dy > 0.015 && dx.abs() <= dy * 1.05 + 0.04;
            if left || up {
                words.push(w.to_string());
            }
        }
    }
    let n = words.len();
    (line, words.split_off(n.saturating_sub(18)))
}

/// The four screen corners of a page box (fractions).
fn quad(pl: &Placement, b: [f64; 4]) -> [Pos2; 4] {
    let [w, h] = pl.image;
    let p = |x: f64, y: f64| pl.to_screen(x * w, y * h);
    [p(b[0], b[1]), p(b[0] + b[2], b[1]), p(b[0] + b[2], b[1] + b[3]), p(b[0], b[1] + b[3])]
}

fn outline(painter: &egui::Painter, q: [Pos2; 4], fill: Color32, stroke: Stroke) {
    painter.add(egui::Shape::convex_polygon(q.to_vec(), fill, stroke));
}

/// A small label with a backing.
fn tag(painter: &egui::Painter, at: Pos2, text: String, fg: Color32, bg: Color32, align: egui::Align2) -> egui::Rect {
    let g = painter.layout_no_wrap(text, egui::FontId::proportional(tokens().typ.caption.size), fg);
    let r = align.anchor_size(at, g.size()).expand2(egui::vec2(6.0, 3.0));
    painter.rect_filled(r, egui::CornerRadius::same(5), bg);
    painter.galley(r.min + egui::vec2(6.0, 3.0), g, fg);
    r
}

impl NativeApp {
    /// The text layer the page tools use (the one the text pane shows).
    fn tool_layer(&self) -> Option<(String, TextLayer)> {
        let Some(Ok(d)) = &self.page_data.data else { return None };
        crate::textpane::shown(d, &self.ui_state.text).map(|(n, l)| (n.to_string(), l.clone()))
    }

    /// Draw the tools and handle the pointer. Returns true when a click was used here (so the
    /// overlays do not also take it).
    pub(crate) fn page_tools(&mut self, ui: &mut egui::Ui, response: &egui::Response, pl: &Placement) -> bool {
        let painter = ui.painter_at(pl.rect);
        let p = palette(ui);
        let accent = p.accent.color();
        let [iw, ih] = pl.image;
        let frac = |q: [f64; 2]| [q[0] / iw, q[1] / ih];
        let layer = self.tool_layer();
        let mut used = false;

        // grid: tenths of the page
        if self.tools.grid {
            let s = Stroke::new(1.0, accent.gamma_multiply(0.45));
            for i in 1..10 {
                let f = i as f64 / 10.0;
                painter.line_segment([pl.to_screen(f * iw, 0.0), pl.to_screen(f * iw, ih)], s);
                painter.line_segment([pl.to_screen(0.0, f * ih), pl.to_screen(iw, f * ih)], s);
            }
        }

        // the transcription over the image, each line in its box
        if self.ui_state.text.over_image {
            if let Some((name, l)) = &layer {
                let m = pl_manuscript(self);
                let font = if crate::textpane::is_alphabet(name) { self.fonts.alphabet_font(&m, name) } else { self.fonts.current(&m) };
                let fam = font.as_ref().filter(|_| l.font || crate::textpane::is_alphabet(name)).and_then(|f| self.fonts.family(ui.ctx(), &m, f)).unwrap_or(egui::FontFamily::Proportional);
                let a = self.ui_state.text.opacity;
                for line in &l.lines {
                    let Some(b) = &line.r#box else { continue };
                    let q = quad(pl, [b.x, b.y, b.w, b.h]);
                    let h = q[0].distance(q[3]).max(4.0);
                    outline(&painter, q, p.canvas.color().gamma_multiply(a * 0.5), Stroke::NONE);
                    // upright text only when the page is not turned sideways
                    let bb = egui::Rect::from_points(&q);
                    // the size follows the box's height; "fit to line" stretches or narrows the line to
                    // the box's width (within limits), "natural" only shrinks a line that is too wide
                    let room = (q[0].distance(q[1]) - 4.0).max(1.0);
                    let color = p.text.color().gamma_multiply(a);
                    let ppp = ui.ctx().pixels_per_point();
                    let probe = self.fonts.clamp_size(&fam, 20.0, ppp);
                    let per_pt = painter.layout_no_wrap(line.text.clone(), egui::FontId::new(probe, fam.clone()), color).size().x / probe;
                    let (size, sx) = crate::textpane::fit_line(per_pt, room, h, self.ui_state.text.fit);
                    let size = self.fonts.clamp_size(&fam, size, ppp);
                    let g = painter.layout_no_wrap(line.text.clone(), egui::FontId::new(size, fam.clone()), color);
                    let at = pos2(bb.min.x + 2.0, bb.center().y - g.size().y / 2.0);
                    draw_scaled(&painter.with_clip_rect(bb), at, g, color, sx);
                }
            }
        }

        // line boxes
        let selected = self.tools.line.clone();
        if let Some((name, l)) = &layer {
            for line in &l.lines {
                let Some(b) = &line.r#box else { continue };
                let on = selected.as_ref().is_some_and(|(x, n)| x == name && *n == line.n);
                if !self.tools.lines && !on {
                    continue;
                }
                let q = quad(pl, [b.x, b.y, b.w, b.h]);
                let fill = if on { accent.gamma_multiply(0.22) } else { Color32::TRANSPARENT };
                outline(&painter, q, fill, Stroke::new(if on { 2.0 } else { 1.0 }, if on { accent } else { accent.gamma_multiply(0.7) }));
                if self.tools.lines {
                    tag(&painter, q[0] - egui::vec2(4.0, 0.0), line.n.clone(), p.text.color(), p.overlay.color(), egui::Align2::RIGHT_TOP);
                }
            }
        }

        // pointer
        let hover = self.viewer.hover.filter(|h| pl.rect.contains(*h));
        let (primary_start, dragging, stopped, at) = match self.script_pointer.take() {
            Some(sp) => {
                if !sp.stop {
                    self.script_pointer = Some(ScriptPointer { start: false, ..sp });
                }
                (sp.start, !sp.stop, sp.stop, Some(pl.to_image(sp.at)))
            }
            None => (
                response.drag_started_by(egui::PointerButton::Primary),
                response.dragged_by(egui::PointerButton::Primary),
                response.drag_stopped_by(egui::PointerButton::Primary),
                response.interact_pointer_pos().map(|s| pl.to_image(s)),
            ),
        };
        match self.tools.mode.clone() {
            Mode::Measure => {
                if let Some(a) = at {
                    if primary_start {
                        self.tools.measure = Some(Measure { a, b: a });
                    } else if dragging {
                        if let Some(m) = &mut self.tools.measure {
                            m.b = a;
                        }
                    }
                }
            }
            Mode::CropItem | Mode::AskRegion | Mode::MarkLine(..) => {
                if let Some(a) = at {
                    if primary_start {
                        self.tools.drag = Some(Drag { a, b: a });
                    } else if dragging {
                        if let Some(d) = &mut self.tools.drag {
                            d.b = a;
                        }
                    }
                }
                if stopped {
                    if let Some(b) = self.tools.drag.take().and_then(|d| d.normalised(pl.image)) {
                        self.finish_box(b);
                    }
                }
            }
            Mode::PlaceNote => {
                if response.clicked() {
                    if let Some(a) = at {
                        self.start_note(Some(frac(a)), None, ws_core::AnnotationKind::Note, "");
                        self.tools.mode = Mode::None;
                        used = true;
                    }
                }
            }
            Mode::PlaceTag(tag_name) => {
                if response.clicked() {
                    if let Some(a) = at {
                        self.stamp_tag(frac(a), &tag_name);
                        used = true;
                    }
                }
            }
            Mode::None => {
                // a click on a line box selects the line
                if response.clicked() && self.tools.lines {
                    if let (Some(a), Some((name, l))) = (at, &layer) {
                        let f = frac(a);
                        if let Some(line) = l.lines.iter().find(|x| x.r#box.as_ref().is_some_and(|b| f[0] >= b.x && f[0] <= b.x + b.w && f[1] >= b.y && f[1] <= b.y + b.h)) {
                            self.tools.line = Some((name.clone(), line.n.clone()));
                            self.scroll_line = true;
                            used = true;
                        }
                    }
                }
            }
        }

        // the measuring line
        if let Some(m) = self.tools.measure {
            let (a, b) = (pl.to_screen(m.a[0], m.a[1]), pl.to_screen(m.b[0], m.b[1]));
            painter.line_segment([a, b], Stroke::new(3.0, Color32::from_black_alpha(160)));
            painter.line_segment([a, b], Stroke::new(1.5, accent));
            for e in [a, b] {
                painter.circle_filled(e, 4.0, accent);
            }
            let text = format!("{:.0} px  ·  {:.1}% of width  ·  {:.1}°", m.length(), 100.0 * m.length() / iw, m.angle());
            tag(&painter, b + egui::vec2(10.0, -10.0), text, p.text.color(), p.overlay.color(), egui::Align2::LEFT_BOTTOM);
        }
        // the box being dragged
        if let Some(d) = self.tools.drag {
            let b = [d.a[0].min(d.b[0]) / iw, d.a[1].min(d.b[1]) / ih, (d.a[0] - d.b[0]).abs() / iw, (d.a[1] - d.b[1]).abs() / ih];
            outline(&painter, quad(pl, b), accent.gamma_multiply(0.15), Stroke::new(1.5, accent));
        }
        // the context cone
        if self.tools.cone {
            if let (Some(h), Some((_, l))) = (hover, &layer) {
                let q = frac(pl.to_image(h));
                let (line, words) = cone_words(l, q);
                let r = pl.rect;
                let cone = vec![h, pos2((h.x - 190.0).max(r.min.x), (h.y - 190.0).max(r.min.y)), pos2((h.x + 190.0).min(r.max.x), (h.y - 190.0).max(r.min.y))];
                let teal = Color32::from_rgb(70, 214, 200);
                painter.add(egui::Shape::convex_polygon(cone, teal.gamma_multiply(0.14), Stroke::new(1.5, teal)));
                painter.rect_stroke(egui::Rect::from_min_max(pos2((h.x - 160.0).max(r.min.x), h.y - 16.0), pos2(h.x, h.y + 16.0)), egui::CornerRadius::same(4), Stroke::new(1.5, accent), egui::StrokeKind::Inside);
                let title = format!("Context cone · {}", line.unwrap_or_else(|| format!("({:.0}%, {:.0}%)", q[0] * 100.0, q[1] * 100.0)));
                let body = if words.is_empty() { "Move over positioned text lines to list the words above and to the left".to_string() } else { format!("Words in view (3 left, 8 lines up): {}", words.join(" · ")) };
                let card = egui::Rect::from_min_size(r.left_bottom() + egui::vec2(12.0, -72.0), egui::vec2((r.width() - 24.0).min(560.0), 60.0));
                painter.rect_filled(card, egui::CornerRadius::same(8), p.overlay.color());
                painter.text(card.min + egui::vec2(10.0, 8.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(tokens().typ.body.size), p.text.color());
                let g = painter.layout(body, egui::FontId::proportional(tokens().typ.caption.size), p.text_muted.color(), card.width() - 20.0);
                painter.galley(card.min + egui::vec2(10.0, 30.0), g, p.text_muted.color());
            }
        }
        // what a drag tool is waiting for
        let hint = match &self.tools.mode {
            Mode::Measure if self.tools.measure.is_none() => Some("Drag from one point to another to measure. Esc stops.".to_string()),
            Mode::CropItem => Some("Drag a box over the part to save to the shelf. Esc cancels.".into()),
            Mode::AskRegion => Some("Drag a box over the region to ask about. Esc cancels.".into()),
            Mode::MarkLine(_, n) => Some(format!("Drag a box over line {n} to mark its position. Esc cancels.")),
            Mode::PlaceNote => Some("Click the spot on the page for your note. Esc cancels.".into()),
            Mode::PlaceTag(t) => Some(format!("Click the page to stamp #{t}. Esc stops.")),
            _ => None,
        };
        if let Some(h) = hint {
            tag(&painter, pl.rect.center_bottom() - egui::vec2(0.0, 16.0), h, p.on_accent.color(), accent, egui::Align2::CENTER_BOTTOM);
        }
        if !matches!(self.tools.mode, Mode::None) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        used
    }

    /// A box was dragged (fractions of the image) for the current tool.
    fn finish_box(&mut self, b: [f64; 4]) {
        let Some(page) = self.viewer.page().cloned() else { return };
        let look = crate::crop::Look { orient: self.tools.conf.orient, invert: self.tools.conf.invert, filter: self.filters.shown.clone() };
        match self.tools.mode.clone() {
            Mode::CropItem => {
                self.crop_job = Some(crate::crop::save_item(self.store.clone(), self.opts.library_dir.clone(), self.opts.author.clone(), page, b, look));
                self.status = "Saving the item to the shelf…".into();
                self.tools.mode = Mode::None;
            }
            Mode::AskRegion => {
                self.crop_job = Some(crate::crop::take_image(self.opts.library_dir.clone(), page, b, look));
                self.status = "Taking the region…".into();
                self.tools.mode = Mode::None;
            }
            Mode::MarkLine(layer, n) => {
                if let Err(e) = self.save_line_box(&layer, &n, b) {
                    self.status = format!("Line {n}: {e}");
                    crate::applog::error(self.status.clone());
                }
                self.tools.line = Some((layer, n));
                self.tools.mode = Mode::None;
            }
            _ => {}
        }
    }

    /// Take a finished crop job.
    pub(crate) fn poll_crop(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.crop_job else { return };
        let Ok(done) = rx.try_recv() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        };
        self.crop_job = None;
        match done {
            crate::crop::Done::Saved(key) => {
                self.status = "Saved to the items shelf".into();
                crate::applog::info(format!("item {key} saved"));
                self.shelf.refresh();
            }
            crate::crop::Done::Image(img) => {
                ctx.copy_image(img);
                self.status = "Region copied: paste it into the assistant".into();
                self.open_assistant(ctx);
            }
            crate::crop::Done::Failed(e) => {
                self.status = format!("Crop: {e}");
                crate::applog::error(self.status.clone());
            }
        }
    }

    /// The assistant lives in the browser UI: open the page there.
    pub(crate) fn open_assistant(&mut self, ctx: &egui::Context) {
        if let (Some(base), Some(p)) = (self.opts.web_url.as_deref(), self.viewer.page()) {
            ctx.open_url(egui::OpenUrl::new_tab(crate::commands::run::web_page_url(base, &p.manuscript, &p.page)));
        }
    }
}

/// Draw a galley stretched horizontally by `sx` about its left edge (1 draws it as it is).
fn draw_scaled(painter: &egui::Painter, at: Pos2, g: std::sync::Arc<egui::Galley>, color: Color32, sx: f32) {
    if (sx - 1.0).abs() < 1e-3 {
        painter.galley(at, g, color);
        return;
    }
    let ctx = painter.ctx();
    let mut tess = egui::epaint::Tessellator::new(ctx.pixels_per_point(), Default::default(), ctx.fonts(|f| f.font_image_size()), Vec::new());
    let mut mesh = egui::Mesh::default();
    tess.tessellate_text(&egui::epaint::TextShape::new(at, g, color), &mut mesh);
    for v in &mut mesh.vertices {
        v.pos.x = at.x + (v.pos.x - at.x) * sx;
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn pl_manuscript(app: &NativeApp) -> String {
    app.viewer.page().map(|p| p.manuscript.clone()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ws_core::{LineBox, TextLine};

    #[test]
    fn the_cone_lists_words_left_and_above() {
        let line = |n: &str, y: f64, text: &str| TextLine { n: n.into(), text: text.into(), r#box: Some(LineBox { x: 0.1, y, w: 0.8, h: 0.04 }), glyphs: None, conf: None, flags: vec![] };
        let l = TextLayer { label: "t".into(), font: false, note: None, lines: vec![line("1", 0.1, "aa bb cc dd"), line("2", 0.2, "ee ff gg hh"), line("3", 0.6, "far away")] };
        let (cur, words) = cone_words(&l, [0.55, 0.22]);
        assert_eq!(cur.as_deref(), Some("2: ee ff gg hh"));
        assert!(words.contains(&"ff".to_string()) && !words.contains(&"ee".to_string()), "left, within 0.18 of the width: {words:?}");
        assert!(!words.contains(&"hh".to_string()), "right of the pointer on the same line");
        assert!(words.contains(&"cc".to_string()) && !words.contains(&"aa".to_string()), "the line above, inside the cone: {words:?}");
        assert!(!words.iter().any(|w| w == "far"), "lines below are not in the cone");
        let (none, _) = cone_words(&l, [0.5, 0.9]);
        assert!(none.is_none());
    }
}

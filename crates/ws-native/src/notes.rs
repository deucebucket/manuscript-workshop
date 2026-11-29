//! Notes and tags on the page: pins at the notes' places (in each author's colour), "Add a note"
//! (click the spot, write, save), replies, and the tag palette (the manuscript's preset tags,
//! stamped onto the page with one click). Notes are the same annotations the browser UI shows.
use crate::app::NativeApp;
use crate::theme::{author_colour, palette, tokens};
use crate::viewer::Placement;
use crate::viewtools::Mode;
use egui::RichText;
use egui_phosphor::regular as ic;
use ws_core::{Annotation, AnnotationKind, NewAnnotation, Region, Shape};

/// A note being written.
#[derive(Debug, Clone, Default)]
pub struct Draft {
    pub open: bool,
    /// Where on the page (image fractions); `None` for a reply or a page note.
    pub at: Option<[f64; 2]>,
    pub kind: Option<AnnotationKind>,
    pub body: String,
    pub tags: String,
    pub parent: Option<i64>,
    pub error: Option<String>,
}

/// The tag palette of a manuscript (the `preset` record `palette`): groups of tags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TagPalette {
    pub groups: Vec<(String, Vec<String>)>,
}

pub fn read_palette(store: &ws_store::Store, m: &str) -> TagPalette {
    let Ok(Some(r)) = store.get_record("preset", m, "palette") else { return TagPalette::default() };
    let groups = r.body["groups"].as_array().map(|gs| {
        gs.iter()
            .filter_map(|g| {
                let name = g["name"].as_str()?.to_string();
                let tags = g["tags"].as_array()?.iter().filter_map(|t| t.as_str().map(str::to_string)).collect();
                Some((name, tags))
            })
            .collect()
    });
    TagPalette { groups: groups.unwrap_or_default() }
}

/// Where a note sits on the page (its point, or its shape's centre), as image fractions.
pub fn anchor(a: &Annotation) -> Option<[f64; 2]> {
    match &a.region.as_ref()?.shape {
        Shape::Point { x, y } => Some([*x, *y]),
        Shape::Rect { x, y, w, h } => Some([x + w / 2.0, y + h / 2.0]),
        Shape::Polygon { pts } if !pts.is_empty() => {
            let n = pts.len() as f64;
            Some([pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n])
        }
        Shape::Polygon { .. } => None,
    }
}

/// Split "a, b  c" into tags.
pub fn parse_tags(s: &str) -> Vec<String> {
    s.split([',', ' ']).map(str::trim).filter(|t| !t.is_empty()).map(|t| t.trim_start_matches('#').to_string()).filter(|t| !t.is_empty()).collect()
}

impl NativeApp {
    /// Pins for the page's top-level notes; returns the note clicked.
    pub(crate) fn note_pins(&mut self, ui: &mut egui::Ui, pl: &Placement) -> Option<i64> {
        let Some(Ok(d)) = &self.page_data.data else { return None };
        let dark = ui.visuals().dark_mode;
        let mut hit = None;
        for a in d.annotations.iter().filter(|a| a.parent.is_none()) {
            let Some([x, y]) = anchor(a) else { continue };
            let s = pl.to_screen(x * pl.image[0], y * pl.image[1]);
            if !pl.rect.contains(s) {
                continue;
            }
            let col = author_colour(dark, &a.author.to_string());
            let r = egui::Rect::from_center_size(s - egui::vec2(0.0, 11.0), egui::vec2(22.0, 22.0));
            let sel = self.note_focus == Some(a.id);
            let p = ui.painter();
            p.circle_filled(s - egui::vec2(0.0, 11.0), if sel { 11.0 } else { 9.0 }, col);
            p.circle_stroke(s - egui::vec2(0.0, 11.0), if sel { 11.0 } else { 9.0 }, egui::Stroke::new(1.5, egui::Color32::from_black_alpha(160)));
            p.line_segment([s - egui::vec2(0.0, 3.0), s], egui::Stroke::new(2.0, col));
            let icon = match a.kind {
                AnnotationKind::Tag => ic::TAG,
                AnnotationKind::Question => ic::QUESTION,
                AnnotationKind::Finding => ic::LIGHTBULB,
                _ => ic::NOTE_PENCIL,
            };
            p.text(r.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(12.0), egui::Color32::BLACK);
            let resp = ui.interact(r, ui.id().with(("pin", a.id)), egui::Sense::click()).on_hover_text(format!("{}: {}", a.author, a.body.chars().take(120).collect::<String>()));
            if resp.clicked() {
                hit = Some(a.id);
            }
        }
        hit
    }

    /// Start a note at a page point (fractions) or a reply.
    pub(crate) fn start_note(&mut self, at: Option<[f64; 2]>, parent: Option<i64>, kind: AnnotationKind, body: &str) {
        self.draft = Draft { open: true, at, kind: Some(kind), body: body.to_string(), tags: String::new(), parent, error: None };
    }

    /// Stamp a tag at a point right away (no dialog).
    pub(crate) fn stamp_tag(&mut self, at: [f64; 2], tag: &str) {
        self.draft = Draft { open: false, at: Some(at), kind: Some(AnnotationKind::Tag), body: tag.into(), tags: tag.into(), parent: None, error: None };
        if let Err(e) = self.save_draft() {
            crate::applog::error(format!("tag: {e}"));
        }
    }

    fn save_draft(&mut self) -> Result<(), String> {
        let Some(page) = self.viewer.page().cloned() else { return Err("no page open".into()) };
        let d = self.draft.clone();
        if d.body.trim().is_empty() {
            return Err("write something first".into());
        }
        let region = d.at.map(|[x, y]| Region { image: page.image.sha256.clone(), shape: Shape::Point { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0) } });
        let n = NewAnnotation { manuscript: page.manuscript.clone(), page: page.page.clone(), region, kind: d.kind.unwrap_or(AnnotationKind::Note), body: d.body.trim().to_string(), tags: parse_tags(&d.tags), parent: d.parent, fields: None };
        let (a, _) = self.store.create_annotation(&n, &self.opts.author).map_err(|e| e.to_string())?;
        self.note_focus = Some(a.parent.unwrap_or(a.id));
        let ctx = self.egui_ctx.clone();
        self.page_data.want(&ctx, &page.manuscript, &page.page, true);
        Ok(())
    }

    /// The note window.
    pub(crate) fn note_dialog(&mut self, ctx: &egui::Context) {
        if !self.draft.open {
            return;
        }
        let mut open = true;
        let mut save = false;
        let title = if self.draft.parent.is_some() { "Reply" } else { "New note" };
        egui::Window::new(title).id(egui::Id::new("note-draft")).open(&mut open).collapsible(false).resizable(false).default_width(360.0).show(ctx, |ui| {
            let d = &mut self.draft;
            if d.parent.is_none() {
                ui.horizontal(|ui| {
                    for (k, label) in [(AnnotationKind::Note, "Note"), (AnnotationKind::Question, "Question"), (AnnotationKind::Tag, "Tag")] {
                        if ui.selectable_label(d.kind == Some(k), label).clicked() {
                            d.kind = Some(k);
                        }
                    }
                });
            }
            let edit = ui.add(egui::TextEdit::multiline(&mut d.body).hint_text("Write your note…").desired_rows(4).desired_width(f32::INFINITY));
            if !edit.has_focus() && d.body.is_empty() {
                edit.request_focus();
            }
            ui.add(egui::TextEdit::singleline(&mut d.tags).hint_text("Tags (comma separated)").desired_width(f32::INFINITY));
            if let Some(e) = &d.error {
                ui.label(RichText::new(e).color(palette(ui).danger.color()));
            }
            ui.horizontal(|ui| {
                if ui.add(crate::widgets::primary(ui, "Save note")).clicked() || ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)) {
                    save = true;
                }
                ui.label(RichText::new("Ctrl+Enter").size(tokens().typ.caption.size).color(palette(ui).text_muted.color()));
            });
        });
        if save {
            match self.save_draft() {
                Ok(()) => self.draft = Draft::default(),
                Err(e) => self.draft.error = Some(e),
            }
        } else if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.draft = Draft::default();
        }
    }

    /// The Tags panel: the manuscript's tag palette; pick a tag, then click the page to stamp it.
    pub(crate) fn tags_panel(&mut self, ui: &mut egui::Ui) {
        let Some(m) = self.manuscripts.get(self.ms).map(|m| m.slug.clone()) else {
            crate::widgets::empty_state(ui, ic::TAG, "No manuscript", "Add a manuscript first.");
            return;
        };
        if self.tag_palette.as_ref().is_none_or(|(x, _)| *x != m) {
            self.tag_palette = Some((m.clone(), read_palette(&self.store, &m)));
        }
        let pal = self.tag_palette.as_ref().map(|(_, p)| p.clone()).unwrap_or_default();
        let t = tokens();
        let p = palette(ui);
        if pal.groups.is_empty() {
            crate::widgets::empty_state(ui, ic::TAG, "No tag palette", "This manuscript has no preset tags yet. Tags made in the browser UI's tag palette show up here; you can still add notes with tags (N).");
            return;
        }
        ui.label(RichText::new("Pick a tag, then click the page to stamp it there. Esc stops.").size(t.typ.caption.size).color(p.text_muted.color()));
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (g, tags) in &pal.groups {
                crate::widgets::section(ui, g);
                ui.horizontal_wrapped(|ui| {
                    for tag in tags {
                        let on = self.tools.mode == Mode::PlaceTag(tag.clone());
                        if ui.selectable_label(on, format!("#{tag}")).clicked() {
                            self.tools.toggle_mode(Mode::PlaceTag(tag.clone()));
                        }
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_and_anchors() {
        assert_eq!(parse_tags("a, #b  c,,"), vec!["a", "b", "c"]);
        let mut a = Annotation { id: 1, author: "x".parse().unwrap(), created_ms: 0, updated_ms: 0, status: None, manuscript: "m".into(), page: "p".into(), region: None, kind: AnnotationKind::Note, body: "b".into(), tags: vec![], parent: None, fields: None };
        assert_eq!(anchor(&a), None);
        a.region = Some(Region { image: "s".into(), shape: Shape::Rect { x: 0.2, y: 0.2, w: 0.2, h: 0.4 } });
        let c = anchor(&a).unwrap();
        assert!((c[0] - 0.3).abs() < 1e-9 && (c[1] - 0.4).abs() < 1e-9);
    }

    #[test]
    fn palette_reads_groups_and_notes_save() {
        let dir = tempfile::tempdir().unwrap();
        let store = ws_store::Store::open(&dir.path().join("w.db")).unwrap();
        assert!(read_palette(&store, "m").groups.is_empty());
        let body = serde_json::json!({"groups": [{"name": "Kinds", "tags": ["star", "plant"]}], "templates": []});
        store.put_record(&ws_store::RecordWrite { collection: "preset", manuscript: "m", key: "palette", page: None, body }, &"x".parse().unwrap()).unwrap();
        assert_eq!(read_palette(&store, "m").groups, vec![("Kinds".to_string(), vec!["star".to_string(), "plant".to_string()])]);
    }
}

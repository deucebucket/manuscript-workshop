//! The "Add text" window: pick a transcription file, see how it lines up, import it as a layer.
use ws_texts::{AlignMethod, Preview};

#[derive(Default)]
pub struct TextState {
    pub slug: String,
    pub title: String,
    pub path: String,
    pub layer: String,
    pub seq: u64,
    pub busy: bool,
    pub importing: bool,
    pub preview: Option<Preview>,
    pub error: Option<String>,
    pub result: Option<String>,
}

pub enum TextAction {
    Preview,
    Pick,
    Import,
}

/// A layer name made from a file name: letters, digits and `. _ : -` only.
pub fn default_layer_name(path: &str) -> String {
    let stem = std::path::Path::new(path.trim()).file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let s: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-') { c } else { '-' }).collect();
    let s: String = s.trim_matches('-').chars().take(128).collect();
    if s.is_empty() { "imported".into() } else { s }
}

pub fn layer_problem(name: &str) -> Option<String> {
    (!ws_core::valid_key(name) || name.contains('@')).then(|| "use 1-128 of letters, digits and . _ : -".to_string())
}

pub fn method_name(m: AlignMethod) -> &'static str {
    match m {
        AlignMethod::Label => "by page label",
        AlignMethod::ImageName => "by image file name",
        AlignMethod::Order => "by order",
        AlignMethod::None => "no match",
    }
}

impl TextState {
    pub fn new(slug: &str, title: &str) -> TextState {
        TextState { slug: slug.into(), title: title.into(), ..Default::default() }
    }

    pub fn can_import(&self) -> bool {
        !self.busy
            && !self.importing
            && layer_problem(&self.layer).is_none()
            && self.preview.as_ref().is_some_and(|p| !p.alignment.matches.is_empty())
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<TextAction> {
        let mut action = None;
        ui.label(format!("Add a transcription to {}", self.title));
        ui.horizontal(|ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut self.path).hint_text("path of a text file").desired_width(380.0));
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Choose file…").clicked() {
                action = Some(TextAction::Pick);
            }
            let can = !self.busy && !self.path.trim().is_empty();
            let clicked = ui.add_enabled(can, egui::Button::new("Preview")).clicked();
            if can && (clicked || enter) {
                action = Some(TextAction::Preview);
            }
            if self.busy {
                ui.spinner();
            }
        });
        ui.weak("Plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV or hOCR; the format is found from the content.");
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::palette(ui).danger.color(), e);
        }
        if let Some(p) = &self.preview {
            ui.separator();
            ui.label(format!("{}: {} page(s), {} line(s)", p.format.name(), p.pages, p.lines));
            ui.label(format!(
                "aligned {}: {} matched, {} text page(s) without a manuscript page, {} manuscript page(s) without text",
                method_name(p.alignment.method),
                p.alignment.matches.len(),
                p.alignment.unmatched_parsed.len(),
                p.alignment.unmatched_pages.len()
            ));
            egui::ScrollArea::vertical().id_salt("text-sample").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                for pg in p.sample.iter().take(8) {
                    let to = pg.matched_to.as_deref().unwrap_or("(no match)");
                    ui.strong(format!("{} -> {to}: {} line(s), {} with a box", pg.id.as_deref().unwrap_or("-"), pg.lines, pg.boxes));
                    for s in &pg.sample {
                        ui.monospace(s);
                    }
                }
            });
            for w in &p.warnings {
                ui.colored_label(crate::theme::palette(ui).warning.color(), w);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Layer name");
            ui.add(egui::TextEdit::singleline(&mut self.layer).desired_width(220.0));
            if let Some(p) = layer_problem(&self.layer) {
                ui.colored_label(crate::theme::palette(ui).danger.color(), p);
            }
        });
        if let Some(r) = &self.result {
            ui.colored_label(crate::theme::palette(ui).success.color(), r);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(self.can_import(), egui::Button::new("Import text")).clicked() {
                action = Some(TextAction::Import);
            }
            if self.importing {
                ui.spinner();
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_names_from_file_names() {
        assert_eq!(default_layer_name("/x/My Text (v2).txt"), "My-Text--v2");
        assert_eq!(default_layer_name("/x/diplomatic.tsv"), "diplomatic");
        assert_eq!(default_layer_name(""), "imported");
        assert_eq!(default_layer_name("/x/@@@.txt"), "imported");
        assert!(layer_problem(&default_layer_name("/x/some file.txt")).is_none());
    }

    #[test]
    fn layer_name_rules() {
        assert!(layer_problem("good.name_1:a-b").is_none());
        assert!(layer_problem("").is_some());
        assert!(layer_problem("a@b").is_some());
        assert!(layer_problem("has space").is_some());
    }

    #[test]
    fn import_needs_a_matching_preview_and_a_valid_name() {
        let mut s = TextState::new("m", "M");
        s.layer = "ok".into();
        assert!(!s.can_import(), "no preview yet");
        let mut pv = ws_texts::preview(b"hello\nworld\n", Some("t.txt"), &[]).unwrap();
        s.preview = Some(pv.clone());
        assert!(!s.can_import(), "nothing matches");
        pv.alignment.matches.push((0, "p1".into()));
        s.preview = Some(pv);
        assert!(s.can_import());
        s.layer = "bad name".into();
        assert!(!s.can_import());
    }
}

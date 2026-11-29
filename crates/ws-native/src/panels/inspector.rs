//! The Inspector: the selected overlay item, the open page, and the manuscript with its source,
//! licence and attribution (read from the import's provenance file on a worker thread).
use crate::app::NativeApp;
use crate::theme::{palette, tokens};
use crate::widgets::{empty_state, section};
use egui::RichText;
use egui_phosphor::regular as ic;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use ws_library::provenance::{Layout, Provenance, SourceMetadata};

/// Source metadata of the open manuscript.
pub struct MetaLoader {
    library_dir: PathBuf,
    slug: Option<String>,
    rx: Option<Receiver<Result<Option<SourceMetadata>, String>>>,
    pub meta: Option<Result<Option<SourceMetadata>, String>>,
}

impl MetaLoader {
    pub fn new(library_dir: PathBuf) -> MetaLoader {
        MetaLoader { library_dir, slug: None, rx: None, meta: None }
    }

    pub fn want(&mut self, ctx: &egui::Context, slug: &str) {
        if self.slug.as_deref() == Some(slug) {
            if let Some(r) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
                self.meta = Some(r);
                self.rx = None;
            }
            return;
        }
        self.slug = Some(slug.to_string());
        self.meta = None;
        let (tx, rx) = channel();
        let (dir, slug, ctx) = (self.library_dir.clone(), slug.to_string(), ctx.clone());
        std::thread::spawn(move || {
            let r = Layout::new(&dir, &slug).map_err(|e| e.to_string()).and_then(|l| Provenance::load(&l.manuscript_dir).map_err(|e| e.to_string())).map(|p| p.and_then(|p| p.metadata));
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.rx = Some(rx);
    }
}

fn row(ui: &mut egui::Ui, key: &str, value: &str) {
    let p = palette(ui);
    ui.label(RichText::new(key).color(p.text_muted.color()));
    ui.add(egui::Label::new(value).wrap().selectable(true));
    ui.end_row();
}

fn grid(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens();
    egui::Grid::new(id).num_columns(2).spacing([t.space.s3, t.space.s1]).min_col_width(88.0).show(ui, add);
}

impl NativeApp {
    pub(crate) fn inspector_panel(&mut self, ui: &mut egui::Ui) {
        let t = tokens();
        let Some(page) = self.viewer.page().cloned() else {
            empty_state(ui, ic::INFO, "Nothing to inspect", "Open a page; click an overlay item to see its details here.");
            return;
        };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            match &self.overlays.selection {
                Some(s) => {
                    section(ui, "Selected item");
                    grid(ui, "sel", |ui| {
                        row(ui, "Layer", &s.layer);
                        row(ui, "Item", &s.id);
                        row(ui, "Class", &s.class);
                        for (k, v) in &s.info {
                            row(ui, k, v);
                        }
                    });
                    if ui.button(format!("{}  Clear selection", ic::X_CIRCLE)).clicked() {
                        self.queue.push("layers.clear_selection".into());
                    }
                }
                None => {
                    section(ui, "Selected item");
                    ui.weak("Click an overlay item on the page to select it.");
                }
            }
            ui.add_space(t.space.s3);
            section(ui, "Page");
            grid(ui, "page", |ui| {
                row(ui, "Label", &page.label);
                row(ui, "Id", &page.page);
                row(ui, "Position", &format!("{} of {}", self.current.map_or(0, |i| i + 1), self.pages.len()));
                row(ui, "Image", &format!("{} × {} px", page.image.width, page.image.height));
                row(ui, "Checksum", &page.image.sha256.chars().take(16).collect::<String>());
            });
            let Some(m) = self.manuscripts.get(self.ms).cloned() else { return };
            ui.add_space(t.space.s3);
            section(ui, "Manuscript");
            self.meta.want(ui.ctx(), &m.slug);
            let meta = self.meta.meta.clone();
            grid(ui, "ms", |ui| {
                row(ui, "Title", &m.title);
                row(ui, "Slug", &m.slug);
                match &m.source {
                    ws_core::Source::Iiif { manifest_url } => row(ui, "Manifest", manifest_url),
                    ws_core::Source::Folder { .. } => row(ui, "Source", "a local folder"),
                    ws_core::Source::Zip { .. } => row(ui, "Source", "a zip of images"),
                    ws_core::Source::Pdf { .. } => row(ui, "Source", "a PDF"),
                    ws_core::Source::Image { .. } => row(ui, "Source", "one image file"),
                }
                let sm = meta.as_ref().and_then(|r| r.as_ref().ok()).and_then(|m| m.as_ref());
                for (k, v) in [("Shelfmark", sm.and_then(|s| s.shelfmark.clone())), ("Institution", sm.and_then(|s| s.institution.clone())), ("Date", sm.and_then(|s| s.date.clone()))] {
                    if let Some(v) = v.filter(|v| !v.trim().is_empty()) {
                        row(ui, k, &v);
                    }
                }
                let licence = sm.and_then(|s| s.licence.clone()).or(m.license.clone());
                row(ui, "Licence", licence.as_deref().unwrap_or("not stated by the source"));
                row(ui, "Attribution", sm.and_then(|s| s.attribution.as_deref()).unwrap_or("not stated by the source"));
                if let Some(u) = sm.and_then(|s| s.source_url.as_deref()) {
                    row(ui, "Source page", u);
                }
            });
            match &meta {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Reading the source record…");
                    });
                }
                Some(Err(e)) => {
                    ui.colored_label(palette(ui).warning.color(), format!("Source record unavailable: {e}"));
                }
                Some(Ok(_)) => {}
            }
        });
    }
}

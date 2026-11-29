//! The Add window: where to get a manuscript from, and the form that shows what will be imported.
use super::catalogue::CatalogueState;
use super::form::PreviewForm;
use super::search::{SearchAction, SearchState};


#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tab {
    #[default]
    Source,
    Search,
    Catalogue,
}

#[derive(Default)]
pub struct AddState {
    pub open: bool,
    pub tab: Tab,
    pub input: String,
    /// Bumped by every preview request; older answers are ignored.
    pub seq: u64,
    pub busy: bool,
    pub starting: bool,
    pub error: Option<String>,
    pub form: Option<PreviewForm>,
    pub catalogue: Option<CatalogueState>,
    pub search: SearchState,
    /// Result of queueing catalogue rows.
    pub queued: Option<String>,
}

pub enum AddAction {
    Preview,
    PickFile,
    PickFolder,
    Start,
    Close,
    OpenExisting(String),
    PickEntry(String),
    Search,
    SearchPick(String),
    ImportRows,
}

impl AddState {
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<AddAction> {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Source, "Link or file");
            ui.selectable_value(&mut self.tab, Tab::Search, "Search");
            ui.selectable_value(&mut self.tab, Tab::Catalogue, "Catalogue");
        });
        ui.separator();
        match self.tab {
            Tab::Source => self.source_tab(ui),
            Tab::Search => self.search.ui(ui).map(|a| match a {
                SearchAction::Run => AddAction::Search,
                SearchAction::Pick(url) => AddAction::SearchPick(url),
            }),
            Tab::Catalogue => self.catalogue_tab(ui),
        }
    }

    fn source_tab(&mut self, ui: &mut egui::Ui) -> Option<AddAction> {
        let mut action = None;
        ui.label("Paste a manifest, collection, catalogue or viewer page link, or a path; or drop a folder, zip, PDF or images on the window.");
        ui.horizontal(|ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut self.input).hint_text("https://… or a path").desired_width(400.0));
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let can = !self.busy && !self.input.trim().is_empty();
            let clicked = ui.add_enabled(can, egui::Button::new("Preview")).clicked();
            if can && (clicked || enter) {
                action = Some(AddAction::Preview);
            }
            if self.busy {
                ui.spinner();
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Choose file…").on_hover_text("A zip, PDF, IIIF manifest or CSV/TSV catalogue").clicked() {
                action = Some(AddAction::PickFile);
            }
            if ui.button("Choose folder…").on_hover_text("A folder of page images").clicked() {
                action = Some(AddAction::PickFolder);
            }
        });
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::palette(ui).danger.color(), e);
        }
        if self.form.is_some() {
            ui.separator();
            if let Some(a) = self.form_ui(ui) {
                action = Some(a);
            }
        }
        action
    }

    fn form_ui(&mut self, ui: &mut egui::Ui) -> Option<AddAction> {
        let form = self.form.as_mut()?;
        let mut action = None;
        ui.weak(format!("{}: {}", form.kind_name(), form.plan.input));
        if form.is_pick_list() {
            ui.label(format!("{} manuscript(s) listed; pick one to preview:", form.entries().len()));
            let row_h = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
            let entries = form.entries();
            egui::ScrollArea::vertical().id_salt("entries").max_height(300.0).auto_shrink([false, true]).show_rows(ui, row_h, entries.len(), |ui, range| {
                for e in &entries[range] {
                    ui.horizontal(|ui| {
                        if ui.button("Preview").clicked() {
                            action = Some(AddAction::PickEntry(e.manifest_url.clone()));
                        }
                        ui.label(&e.label);
                    });
                }
            });
        } else {
            egui::Grid::new("meta").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                let w = 380.0;
                ui.label("Title");
                ui.add(egui::TextEdit::singleline(&mut form.title).desired_width(w));
                ui.end_row();
                ui.label("Slug");
                ui.add(egui::TextEdit::singleline(&mut form.slug).hint_text("chosen for you").desired_width(w));
                ui.end_row();
                ui.label("Shelfmark");
                ui.add(egui::TextEdit::singleline(&mut form.shelfmark).desired_width(w));
                ui.end_row();
                ui.label("Institution");
                ui.add(egui::TextEdit::singleline(&mut form.institution).desired_width(w));
                ui.end_row();
                ui.label("Date");
                ui.add(egui::TextEdit::singleline(&mut form.date).desired_width(w));
                ui.end_row();
                ui.label("Licence");
                ui.add(egui::Label::new(egui::RichText::new(form.licence()).strong()).wrap());
                ui.end_row();
                ui.label("Attribution");
                ui.add(egui::Label::new(egui::RichText::new(form.attribution()).strong()).wrap());
                ui.end_row();
            });
            if let Some(p) = form.slug_problem() {
                ui.colored_label(crate::theme::palette(ui).danger.color(), p);
            }
            ui.add_space(4.0);
            ui.label(format!("{} page(s)", form.page_count()));
            ui.weak(form.first_labels().join(", ") + if form.page_count() > form.first_labels().len() { " …" } else { "" });
        }
        for w in &form.plan.warnings {
            ui.colored_label(crate::theme::palette(ui).warning.color(), w);
        }
        if let Some(slug) = form.duplicate_of().map(str::to_string) {
            ui.add_space(4.0);
            ui.colored_label(crate::theme::palette(ui).warning.color(), format!("This looks like \"{slug}\", which is already in the library."));
            ui.horizontal(|ui| {
                if ui.button("Open existing").clicked() {
                    action = Some(AddAction::OpenExisting(slug));
                }
                ui.checkbox(&mut form.allow_duplicate, "Import anyway");
            });
        }
        if !form.is_pick_list() {
            ui.add_space(6.0);
            let ok = form.can_start();
            ui.horizontal(|ui| {
                if ui.add_enabled(ok.is_ok() && !self.starting, crate::widgets::primary(ui, "Start")).clicked() {
                    action = Some(AddAction::Start);
                }
                if ui.button("Cancel").clicked() {
                    action = Some(AddAction::Close);
                }
                if self.starting {
                    ui.spinner();
                }
                if let Err(why) = ok {
                    ui.weak(why);
                }
            });
        }
        action
    }

    fn catalogue_tab(&mut self, ui: &mut egui::Ui) -> Option<AddAction> {
        let mut action = None;
        let Some(c) = self.catalogue.as_mut() else {
            ui.label("Open a CSV or TSV catalogue of IIIF manifests with \"Choose file…\" on the first tab, or drop it on the window.");
            return None;
        };
        let d = &c.cat.detected;
        ui.label(format!("{}: {} row(s); manifest column {}", c.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), c.cat.rows.len(), d.manifest.and_then(|i| c.cat.columns.get(i)).map_or("not found", |s| s.as_str())));
        ui.horizontal(|ui| {
            ui.label("Filter");
            ui.add(egui::TextEdit::singleline(&mut c.filter).desired_width(180.0));
            if ui.button("Select all").clicked() {
                c.select_all();
            }
            if ui.button("Select none").clicked() {
                c.select_none();
            }
        });
        let vis = c.visible();
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        egui::ScrollArea::both().id_salt("cat-rows").max_height(340.0).auto_shrink([false, true]).show_rows(ui, row_h, vis.len(), |ui, range| {
            for &i in &vis[range] {
                let has = c.has_manifest(i);
                let r = &c.cat.rows[i];
                let (title, shelf, inst, date) = (r.label(), r.shelfmark.clone().unwrap_or_default(), r.institution.clone().unwrap_or_default(), r.date.clone().unwrap_or_default());
                ui.horizontal(|ui| {
                    ui.add_enabled(has, egui::Checkbox::without_text(&mut c.checked[i]));
                    for (text, width) in [(title, 260.0), (shelf, 110.0), (inst, 140.0), (date, 70.0)] {
                        ui.add_sized([width, row_h - 2.0], egui::Label::new(text).truncate());
                    }
                    if !has {
                        ui.colored_label(crate::theme::palette(ui).danger.color(), "no manifest link");
                    }
                });
            }
        });
        let n = c.selected_count();
        ui.horizontal(|ui| {
            if ui.add_enabled(n > 0, egui::Button::new(format!("Import selected ({n})"))).clicked() {
                action = Some(AddAction::ImportRows);
            }
        });
        if let Some(q) = &self.queued {
            ui.label(q);
        }
        action
    }
}

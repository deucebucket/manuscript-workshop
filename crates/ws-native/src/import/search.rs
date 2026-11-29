//! The Search tab: query box and per-source results.
use ws_discover::{Hit, SourceResult};

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    pub results: Vec<SourceResult>,
    pub busy: bool,
    pub seq: u64,
    pub searched: bool,
}

pub enum SearchAction {
    Run,
    /// Preview this manifest URL.
    Pick(String),
}

pub fn hit_line(h: &Hit) -> String {
    [h.institution.as_deref(), h.shelfmark.as_deref(), h.date.as_deref(), h.licence.as_deref()]
        .into_iter()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

impl SearchState {
    pub fn total_hits(&self) -> usize {
        self.results.iter().map(|r| r.hits.len()).sum()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<SearchAction> {
        let mut action = None;
        ui.horizontal(|ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search open collections (title, shelfmark, subject)").desired_width(380.0));
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let can = !self.busy && !self.query.trim().is_empty();
            let clicked = ui.add_enabled(can, egui::Button::new("Search")).clicked();
            if can && (clicked || enter) {
                action = Some(SearchAction::Run);
            }
            if self.busy {
                ui.spinner();
            }
        });
        if self.searched && !self.busy {
            ui.weak(format!("{} result(s) from {} source(s)", self.total_hits(), self.results.len()));
        }
        egui::ScrollArea::vertical().id_salt("search-results").max_height(400.0).auto_shrink([false, true]).show(ui, |ui| {
            for r in &self.results {
                let title = format!("{} ({})", r.name, r.hits.len());
                egui::CollapsingHeader::new(title).id_salt(&r.source).default_open(true).show(ui, |ui| {
                    if let Some(e) = &r.error {
                        ui.colored_label(crate::theme::palette(ui).danger.color(), e.to_string());
                    }
                    for (i, h) in r.hits.iter().enumerate() {
                        ui.push_id((&r.source, i), |ui| {
                            ui.horizontal(|ui| {
                                if ui.button("Preview").on_hover_text("Read this manifest and show the import form").clicked() {
                                    action = Some(SearchAction::Pick(h.manifest_url.clone()));
                                }
                                ui.vertical(|ui| {
                                    ui.strong(&h.title);
                                    let line = hit_line(h);
                                    if !line.is_empty() {
                                        ui.weak(line);
                                    }
                                });
                            });
                        });
                    }
                });
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(inst: Option<&str>, shelf: Option<&str>) -> Hit {
        Hit {
            source: "s".into(),
            title: "T".into(),
            institution: inst.map(String::from),
            shelfmark: shelf.map(String::from),
            date: Some("1400".into()),
            licence: Some("".into()),
            thumbnail: None,
            manifest_url: "https://e.org/m".into(),
            landing_url: None,
        }
    }

    #[test]
    fn hit_line_skips_missing_and_empty_parts() {
        assert_eq!(hit_line(&hit(Some("A Library"), None)), "A Library · 1400");
        assert_eq!(hit_line(&hit(None, Some("MS 1"))), "MS 1 · 1400");
    }

    #[test]
    fn total_counts_every_source() {
        let r = |n: usize| SourceResult { source: "s".into(), name: "S".into(), hits: vec![hit(None, None); n], error: None };
        let s = SearchState { results: vec![r(2), r(3)], ..Default::default() };
        assert_eq!(s.total_hits(), 5);
    }
}

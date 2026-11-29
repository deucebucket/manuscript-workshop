//! The "Remove manuscript" confirmation window.
use ws_store::ManuscriptRefs;

/// What a removal would delete and what keeps pointing at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveInfo {
    pub pages: u64,
    pub refs: ManuscriptRefs,
    /// The manuscript's library directory (originals, provenance, tiles) exists.
    pub directory: bool,
    /// An import into it is still running.
    pub active_job: bool,
}

impl RemoveInfo {
    /// What will be removed, one line each.
    pub fn removed_lines(&self, slug: &str) -> Vec<String> {
        let mut v = vec![format!("{} page record(s) and the manuscript entry", self.pages)];
        if self.directory {
            v.push(format!("its library folder manuscripts/{slug}/ (original images, provenance, tiles)"));
        }
        v
    }

    /// What stays in the database and is reported instead of deleted.
    pub fn kept_lines(&self) -> Vec<String> {
        let r = &self.refs;
        let mut v = Vec::new();
        for (n, what) in [(r.annotations, "annotation(s)"), (r.records, "record(s) (texts, notes, layers)"), (r.measurements, "measurement(s)")] {
            if n > 0 {
                v.push(format!("{n} {what}"));
            }
        }
        v
    }
}

#[derive(Default)]
pub struct RemoveState {
    pub slug: String,
    pub title: String,
    pub seq: u64,
    pub info: Option<RemoveInfo>,
    pub busy: bool,
    pub error: Option<String>,
}

pub enum RemoveAction {
    Confirm,
}

impl RemoveState {
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<RemoveAction> {
        let mut action = None;
        ui.heading(&self.title);
        match &self.info {
            None if self.error.is_none() => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Checking what depends on it ...");
                });
            }
            None => {}
            Some(info) => {
                ui.label("This will remove:");
                for l in info.removed_lines(&self.slug) {
                    ui.label(format!("  • {l}"));
                }
                let kept = info.kept_lines();
                if kept.is_empty() {
                    ui.label("Nothing else refers to it.");
                } else {
                    ui.label("Still referring to it (kept in the database and the event log, not deleted):");
                    for l in kept {
                        ui.label(format!("  • {l}"));
                    }
                }
                if info.active_job {
                    ui.colored_label(crate::theme::palette(ui).warning.color(), "An import into it is still running: cancel it first.");
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let danger = crate::widgets::destructive(ui, "Remove manuscript");
                    if ui.add_enabled(!self.busy && !info.active_job, danger).clicked() {
                        action = Some(RemoveAction::Confirm);
                    }
                    if self.busy {
                        ui.spinner();
                    }
                });
            }
        }
        if let Some(e) = &self.error {
            ui.colored_label(crate::theme::palette(ui).danger.color(), e);
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_what_goes_and_what_stays() {
        let info = RemoveInfo { pages: 12, refs: ManuscriptRefs { annotations: 3, records: 0, measurements: 1 }, directory: true, active_job: false };
        let gone = info.removed_lines("my-ms");
        assert_eq!(gone.len(), 2);
        assert!(gone[0].starts_with("12 page"));
        assert!(gone[1].contains("manuscripts/my-ms/"));
        assert_eq!(info.kept_lines(), vec!["3 annotation(s)".to_string(), "1 measurement(s)".to_string()]);
    }

    #[test]
    fn nothing_kept_when_nothing_refers() {
        let info = RemoveInfo { pages: 0, refs: ManuscriptRefs::default(), directory: false, active_job: false };
        assert!(info.kept_lines().is_empty());
        assert_eq!(info.removed_lines("x").len(), 1);
    }
}

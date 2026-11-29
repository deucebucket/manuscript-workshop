//! The Transcription panel (text layers of the page) and the Notes and findings panel, both
//! read-only lists of what the store holds for the open page.
use super::page_data::PageData;
use crate::app::NativeApp;
use crate::theme::{author_colour, palette, tokens};
use crate::widgets::{empty_state, error_state, loading_state, section};
use egui::RichText;
use egui_phosphor::regular as ic;
use ws_core::{AnnotationKind, FindingStatus};

/// Loading, error, or the data.
fn state<'a>(app: &'a NativeApp, ui: &mut egui::Ui, what: &str) -> Option<&'a PageData> {
    if app.viewer.page().is_none() {
        empty_state(ui, ic::IMAGE, "No page open", "Pick a page in the Library.");
        return None;
    }
    match &app.page_data.data {
        None => {
            loading_state(ui, &format!("Reading {what}…"));
            None
        }
        Some(Err(e)) => {
            error_state(ui, &format!("Could not read {what}"), e);
            None
        }
        Some(Ok(d)) => Some(d),
    }
}

fn kind_icon(k: AnnotationKind) -> (&'static str, &'static str) {
    match k {
        AnnotationKind::Note => (ic::NOTE_PENCIL, "Note"),
        AnnotationKind::Footnote => (ic::NOTE, "Footnote"),
        AnnotationKind::Tag => (ic::TAG, "Tag"),
        AnnotationKind::Question => (ic::QUESTION, "Question"),
        AnnotationKind::Finding => (ic::FLAG, "Finding"),
    }
}

fn status_text(s: FindingStatus) -> &'static str {
    match s {
        FindingStatus::Supported => "supported",
        FindingStatus::NotSupported => "not supported",
        FindingStatus::OpenLead => "open lead",
        FindingStatus::Mixed => "mixed",
        FindingStatus::Info => "info",
    }
}

fn when(ms: i64) -> String {
    let d = ms / 86_400_000;
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Author and date line, the author in their colour.
fn byline(ui: &mut egui::Ui, author: &str, ms: Option<i64>) {
    let dark = ui.visuals().dark_mode;
    let p = palette(ui);
    let t = tokens();
    ui.horizontal(|ui| {
        ui.label(RichText::new(author).size(t.typ.caption.size).color(author_colour(dark, author)));
        if let Some(ms) = ms {
            ui.label(RichText::new(when(ms)).size(t.typ.caption.size).color(p.text_muted.color()));
        }
    });
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let t = tokens();
    let p = palette(ui);
    egui::Frame::NONE
        .fill(p.raised.color())
        .stroke(egui::Stroke::new(1.0, p.border.color()))
        .corner_radius(egui::CornerRadius::same(t.radius.md))
        .inner_margin(egui::Margin::same(t.space.s3 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        });
    ui.add_space(t.space.s2);
}

impl NativeApp {
    pub(crate) fn transcription_panel(&mut self, ui: &mut egui::Ui) {
        let Some(d) = state(self, ui, "the text layers") else { return };
        if d.texts.is_empty() {
            empty_state(ui, ic::ARTICLE, "No text on this page", "Add a transcription with File › Add text to manuscript (Ctrl+Shift+T).");
            return;
        }
        let t = tokens();
        let p = palette(ui);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (name, layer) in &d.texts {
                egui::CollapsingHeader::new(RichText::new(format!("{}  {}", ic::ARTICLE, layer.label)).strong()).id_salt(("text", name)).default_open(true).show(ui, |ui| {
                    if let Some(note) = &layer.note {
                        ui.label(RichText::new(note).color(p.warning.color()).size(t.typ.caption.size));
                    }
                    egui::Grid::new(("lines", name)).num_columns(2).spacing([t.space.s3, t.space.s1]).striped(false).show(ui, |ui| {
                        for line in &layer.lines {
                            ui.label(RichText::new(&line.n).monospace().color(p.text_muted.color()));
                            ui.add(egui::Label::new(RichText::new(&line.text).size(t.typ.body.size)).wrap().selectable(true));
                            ui.end_row();
                        }
                    });
                    ui.label(RichText::new(format!("{} lines · layer {name}", layer.lines.len())).size(t.typ.caption.size).color(p.text_muted.color()));
                });
                ui.add_space(t.space.s2);
            }
        });
    }

    pub(crate) fn notes_panel(&mut self, ui: &mut egui::Ui) {
        let Some(d) = state(self, ui, "the notes and findings") else { return };
        if d.annotations.is_empty() && d.findings.is_empty() {
            empty_state(ui, ic::CHAT_TEXT, "Nothing noted on this page", "Notes and findings written in the web app or by agents show up here.");
            return;
        }
        let t = tokens();
        let p = palette(ui);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if !d.findings.is_empty() {
                section(ui, &format!("Findings · {}", d.findings.len()));
                for f in &d.findings {
                    card(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(ic::FLAG).color(p.accent.color()));
                            ui.add(egui::Label::new(RichText::new(&f.finding.title).strong()).wrap());
                        });
                        let mut meta = vec![status_text(f.finding.status).to_string()];
                        meta.extend(f.finding.round.as_ref().map(|r| format!("round {r}")));
                        meta.extend(f.finding.tags.iter().map(|x| format!("#{x}")));
                        ui.label(RichText::new(meta.join(" · ")).size(t.typ.caption.size).color(p.text_muted.color()));
                        if !f.finding.body.trim().is_empty() {
                            ui.add(egui::Label::new(&f.finding.body).wrap().selectable(true));
                        }
                        byline(ui, &f.author, None);
                    });
                }
            }
            if !d.annotations.is_empty() {
                section(ui, &format!("Notes · {}", d.annotations.len()));
                for a in &d.annotations {
                    card(ui, |ui| {
                        let (icon, kind) = kind_icon(a.kind);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon).color(p.accent.color()));
                            ui.label(RichText::new(kind).size(t.typ.caption.size).color(p.text_muted.color()));
                            if let Some(s) = &a.status {
                                ui.label(RichText::new(s).size(t.typ.caption.size).color(p.text_muted.color()));
                            }
                        });
                        ui.add(egui::Label::new(&a.body).wrap().selectable(true));
                        if !a.tags.is_empty() {
                            ui.label(RichText::new(a.tags.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(" ")).size(t.typ.caption.size).color(p.text_muted.color()));
                        }
                        byline(ui, &a.author.to_string(), Some(a.updated_ms));
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_are_civil() {
        assert_eq!(super::when(0), "1970-01-01");
        assert_eq!(super::when(951_782_400_000), "2000-02-29");
        assert_eq!(super::when(1_767_225_600_000), "2026-01-01");
    }
}

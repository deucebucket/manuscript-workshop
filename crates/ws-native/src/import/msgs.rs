//! Handling what the background threads send back.
use super::*;

impl ImportUi {
    pub(super) fn on_msg(&mut self, m: Msg, events: &mut Vec<Event>) {
        match m {
            Msg::Previewed { seq, result } if seq == self.add.seq => {
                self.add.busy = false;
                match result {
                    Ok(plan) => self.add.form = Some(PreviewForm::new(plan)),
                    Err(e) => self.add.error = Some(e),
                }
                self.autostart();
            }
            Msg::Catalogue { seq, result } if seq == self.add.seq => {
                self.add.busy = false;
                match result {
                    Ok(c) => {
                        self.add.catalogue = Some(c);
                        self.add.tab = Tab::Catalogue;
                    }
                    Err(e) => self.add.error = Some(e),
                }
            }
            Msg::Started(r) => {
                self.add.starting = false;
                match r {
                    Ok(id) => {
                        self.follow = Some(id);
                        self.shot_job = Some(id);
                        self.add.form = None;
                        self.add.open = false;
                        self.add.input.clear();
                        let ch = self.board.poll(true);
                        events.push(Event::Reload { pages_of: ch.pages_of });
                    }
                    Err(e) => self.add.error = Some(e),
                }
            }
            Msg::Searched { seq, results } if seq == self.add.search.seq => {
                self.add.search.busy = false;
                self.add.search.searched = true;
                self.add.search.results = results;
            }
            Msg::Queued { queued, problems } => {
                let mut s = format!("{queued} import(s) queued; progress is in the jobs strip.");
                for p in &problems {
                    s.push_str(&format!("\n  not queued: {p}"));
                }
                self.add.queued = Some(s);
                let ch = self.board.poll(true);
                events.push(Event::Reload { pages_of: ch.pages_of });
            }
            Msg::TextPreview { seq, result } => {
                if let Some(t) = self.text.as_mut().filter(|t| t.seq == seq) {
                    t.busy = false;
                    match result {
                        Ok(p) => (t.preview, t.error) = (Some(p), None),
                        Err(e) => (t.preview, t.error) = (None, Some(e)),
                    }
                }
            }
            Msg::TextImported(r) => {
                if let Some(t) = self.text.as_mut() {
                    t.importing = false;
                    match r {
                        Ok((c, layer)) => {
                            t.result = Some(format!("layer {layer}: {} page(s) written, {} unchanged", c.written, c.unchanged));
                            t.error = None;
                        }
                        Err(e) => t.error = Some(e),
                    }
                }
            }
            Msg::RemoveInfo { seq, result } => {
                if let Some(r) = self.remove.as_mut().filter(|r| r.seq == seq) {
                    r.busy = false;
                    match result {
                        Ok(i) => r.info = Some(i),
                        Err(e) => r.error = Some(e),
                    }
                }
            }
            Msg::Removed(res) => match res {
                Ok(rep) => {
                    self.remove = None;
                    self.notice = Some(format!("Removed {}: {} page(s); {} annotation(s), {} record(s), {} measurement(s) left in the database.", rep.slug, rep.pages_removed, rep.annotations_left, rep.records_left, rep.measurements_left));
                    events.push(Event::Removed(rep.slug));
                }
                Err(e) => {
                    if let Some(r) = self.remove.as_mut() {
                        r.busy = false;
                        r.error = Some(e);
                    }
                }
            },
            Msg::Picked(what, Some(p)) => match what {
                Pick::SourceFile | Pick::SourceFolder => self.open_add(AddInput::Path(p.to_string_lossy().into_owned())),
                Pick::TextFile => {
                    if let Some(t) = self.text.as_mut() {
                        t.path = p.to_string_lossy().into_owned();
                        t.layer = texts::default_layer_name(&t.path);
                        t.seq += 1;
                        t.busy = true;
                        self.bg.text_preview(t.seq, t.slug.clone(), t.path.clone());
                    }
                }
            },
            // Stale answers and cancelled dialogs.
            _ => {}
        }
    }
}

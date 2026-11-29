//! Keeping the manuscript and page lists current while imports create manuscripts and add pages.
use crate::app::NativeApp;
use crate::import::Event as ImportEvent;

impl NativeApp {
    /// Reload the manuscript list (keeping the open manuscript) and, when `pages` is set, its
    /// page list without leaving the page being viewed. Used while imports add pages.
    pub(crate) fn refresh_library(&mut self, pages: bool) {
        let slug = self.manuscripts.get(self.ms).map(|m| m.slug.clone());
        self.manuscripts = self.store.list_manuscripts().unwrap_or_default();
        let at = slug.as_ref().and_then(|s| self.manuscripts.iter().position(|m| &m.slug == s));
        match at {
            Some(i) => {
                self.ms = i;
                if pages {
                    let fresh = self.store.list_pages(&self.manuscripts[i].slug).unwrap_or_default();
                    let open = self.current.and_then(|c| self.pages.get(c)).map(|p| p.page.clone());
                    let grew = fresh.len() != self.pages.len();
                    self.current = open.and_then(|id| fresh.iter().position(|p| p.page == id));
                    self.pages = fresh;
                    if grew && self.current.is_none() && !self.pages.is_empty() {
                        self.open_page(0);
                    }
                }
            }
            None => self.select_manuscript(0),
        }
    }

    pub(crate) fn import_events(&mut self, events: Vec<ImportEvent>) {
        for e in events {
            match e {
                ImportEvent::Reload { pages_of } => {
                    self.thumbs.retry_missing();
                    let open = self.manuscripts.get(self.ms).is_some_and(|m| pages_of.contains(&m.slug));
                    self.refresh_library(open);
                }
                ImportEvent::Select(slug) => {
                    self.refresh_library(false);
                    if let Some(i) = self.manuscripts.iter().position(|m| m.slug == slug) {
                        if i != self.ms || self.pages.is_empty() {
                            self.select_manuscript(i);
                        }
                    }
                }
                ImportEvent::Removed(slug) => {
                    let was_open = self.manuscripts.get(self.ms).is_some_and(|m| m.slug == slug);
                    self.manuscripts = self.store.list_manuscripts().unwrap_or_default();
                    if was_open || self.ms >= self.manuscripts.len() {
                        self.select_manuscript(0);
                    } else {
                        self.refresh_library(false);
                    }
                }
            }
        }
    }
}

/// Watches the event log for manuscripts added or removed by other clients (the web app, the
/// command line, agents) and asks for a library refresh. The query runs on its own thread.
pub struct EventWatch {
    rx: std::sync::mpsc::Receiver<()>,
}

/// Event kinds that change the library.
pub fn changes_library(kind: &str) -> bool {
    kind.starts_with("manuscript.") || kind.starts_with("import.")
}

impl EventWatch {
    pub fn start(store: ws_store::Store, ctx: &egui::Context) -> EventWatch {
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("ws-native-events".into()).spawn(move || {
            let mut cursor = store.last_event_seq().unwrap_or(0);
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let Ok(events) = store.events_since(cursor, 500) else { continue };
                if let Some(last) = events.last() {
                    cursor = last.seq;
                }
                if events.iter().any(|e| changes_library(&e.kind)) {
                    if tx.send(()).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        });
        EventWatch { rx }
    }

    /// Whether the library changed since the last call.
    pub fn changed(&self) -> bool {
        let mut any = false;
        while self.rx.try_recv().is_ok() {
            any = true;
        }
        any
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn library_events() {
        assert!(super::changes_library("manuscript.imported") && super::changes_library("import.removed"));
        assert!(!super::changes_library("record.updated"));
    }
}

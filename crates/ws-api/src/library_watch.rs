//! `manuscript.added` and `manuscript.removed` events, so open windows refresh their library.
//!
//! The importer (ws-import) writes pages, `import.*` and `manuscript.imported` events but has no
//! notion of "a new manuscript appeared", and imports can also come from the CLI or an add-on in
//! another process. So the server compares the manuscripts in the store with the set it last
//! saw and writes one event per difference: after each poll of an import job it runs, after a
//! removal, and whenever the event log moves on (see `stream::watch_log`). Each event is in the
//! log and on the live bus like any other. Two servers on one database would each announce a
//! change; one server per database is the supported setup.
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Mutex;
use tokio::sync::broadcast;
use ws_core::{Author, Event};
use ws_store::Store;

pub const EVENT_MANUSCRIPT_ADDED: &str = "manuscript.added";
pub const EVENT_MANUSCRIPT_REMOVED: &str = "manuscript.removed";

/// The manuscripts last seen (slug -> title); `None` until the store could be read.
#[derive(Debug, Default)]
pub(crate) struct LibraryWatch {
    known: Mutex<Option<BTreeMap<String, String>>>,
}

fn snapshot(store: &Store) -> Option<BTreeMap<String, String>> {
    store.list_manuscripts().ok().map(|v| v.into_iter().map(|m| (m.slug, m.title)).collect())
}

impl LibraryWatch {
    /// Start from what the store holds now: manuscripts already there are not announced.
    pub(crate) fn new(store: &Store) -> LibraryWatch {
        LibraryWatch { known: Mutex::new(snapshot(store)) }
    }

    /// Announce every manuscript added or removed since the last check. Blocking (store reads).
    /// Returns the events written.
    pub(crate) fn check(&self, store: &Store, bus: &broadcast::Sender<Event>) -> Vec<Event> {
        // Held while writing, so two callers never announce the same change twice.
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let Some(now) = snapshot(store) else { return Vec::new() };
        let Some(before) = known.as_ref() else {
            *known = Some(now);
            return Vec::new();
        };
        let author = Author::Agent("library".into());
        let mut written = Vec::new();
        for (slug, title) in now.iter().filter(|(s, _)| !before.contains_key(*s)) {
            if let Ok(e) = store.append_event(&author, EVENT_MANUSCRIPT_ADDED, json!({"slug": slug, "title": title})) {
                written.push(e);
            }
        }
        for slug in before.keys().filter(|s| !now.contains_key(*s)) {
            if let Ok(e) = store.append_event(&author, EVENT_MANUSCRIPT_REMOVED, json!({"slug": slug})) {
                written.push(e);
            }
        }
        *known = Some(now);
        for e in &written {
            // No subscribers is fine: the event is in the log.
            let _ = bus.send(e.clone());
        }
        written
    }
}

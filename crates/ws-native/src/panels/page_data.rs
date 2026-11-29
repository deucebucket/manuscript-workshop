//! What the text and notes panels show for the open page: its text layers, annotations and
//! findings, read from the store on a worker thread whenever the page changes (or on reload).
use std::sync::mpsc::{channel, Receiver, Sender};
use ws_core::{Annotation, Finding, TextLayer, COLLECTION_FINDING, COLLECTION_TEXT};
use ws_store::Store;

#[derive(Debug, Clone)]
pub struct FindingRow {
    pub author: String,
    pub finding: Finding,
}

#[derive(Debug, Clone, Default)]
pub struct PageData {
    /// (layer name, layer), by name.
    pub texts: Vec<(String, TextLayer)>,
    /// The record key of each text layer, by layer name (for writing a layer back).
    pub text_keys: std::collections::HashMap<String, String>,
    pub annotations: Vec<Annotation>,
    pub findings: Vec<FindingRow>,
    /// Records that could not be read (shown, never fatal).
    pub problems: Vec<String>,
}

type Key = (String, String);

pub struct PageDataLoader {
    store: Store,
    tx: Sender<(u64, Key, Result<PageData, String>)>,
    rx: Receiver<(u64, Key, Result<PageData, String>)>,
    seq: u64,
    pub key: Option<Key>,
    pub data: Option<Result<PageData, String>>,
    pub loading: bool,
}

/// Read everything for one page (runs on a worker thread).
pub fn read(store: &Store, ms: &str, page: &str) -> Result<PageData, String> {
    let mut d = PageData::default();
    for r in store.list_records(COLLECTION_TEXT, ms, Some(page)).map_err(|e| e.to_string())? {
        let name = r.key.split_once('@').map_or(r.key.as_str(), |(l, _)| l).to_string();
        match serde_json::from_value::<TextLayer>(r.body) {
            Ok(t) => {
                d.text_keys.insert(name.clone(), r.key.clone());
                d.texts.push((name, t));
            }
            Err(e) => d.problems.push(format!("text {}: {e}", r.key)),
        }
    }
    d.texts.sort_by(|a, b| a.0.cmp(&b.0));
    d.annotations = store.list_annotations(ms, page).map_err(|e| e.to_string())?;
    for r in store.list_records(COLLECTION_FINDING, ms, Some(page)).map_err(|e| e.to_string())? {
        match serde_json::from_value::<Finding>(r.body) {
            Ok(f) => d.findings.push(FindingRow { author: r.author.to_string(), finding: f }),
            Err(e) => d.problems.push(format!("finding {}: {e}", r.key)),
        }
    }
    Ok(d)
}

impl PageDataLoader {
    pub fn new(store: Store) -> PageDataLoader {
        let (tx, rx) = channel();
        PageDataLoader { store, tx, rx, seq: 0, key: None, data: None, loading: false }
    }

    /// Load the data of this page unless it is already loaded (`force` reloads).
    pub fn want(&mut self, ctx: &egui::Context, ms: &str, page: &str, force: bool) {
        let key = (ms.to_string(), page.to_string());
        if !force && self.key.as_ref() == Some(&key) {
            return;
        }
        self.seq += 1;
        if self.key.as_ref() != Some(&key) {
            self.data = None;
        }
        self.key = Some(key.clone());
        self.loading = true;
        let (store, tx, ctx, seq) = (self.store.clone(), self.tx.clone(), ctx.clone(), self.seq);
        std::thread::spawn(move || {
            let r = read(&store, &key.0, &key.1);
            let _ = tx.send((seq, key, r));
            ctx.request_repaint();
        });
    }

    /// No page open.
    pub fn clear(&mut self) {
        self.key = None;
        self.data = None;
        self.loading = false;
    }

    /// Take finished loads; answers to older requests are dropped.
    pub fn poll(&mut self) {
        while let Ok((seq, key, r)) = self.rx.try_recv() {
            if seq == self.seq && self.key.as_ref() == Some(&key) {
                if let Ok(d) = &r {
                    for p in &d.problems {
                        crate::applog::warn(p.clone());
                    }
                }
                self.data = Some(r);
                self.loading = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_texts_notes_and_findings_of_one_page() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("w.db")).unwrap();
        let who: ws_core::Author = "reader".parse().unwrap();
        let layer = serde_json::json!({"label": "Reading", "lines": [{"n": "1", "text": "first line"}]});
        let w = ws_store::RecordWrite { collection: COLLECTION_TEXT, manuscript: "m", key: "reading@p1", page: Some("p1"), body: layer };
        store.put_record(&w, &who).unwrap();
        let f = serde_json::json!({"title": "A finding", "status": "info"});
        store.put_record(&ws_store::RecordWrite { collection: COLLECTION_FINDING, manuscript: "m", key: "f1", page: Some("p1"), body: f }, &who).unwrap();
        let bad = serde_json::json!({"nonsense": true});
        store.put_record(&ws_store::RecordWrite { collection: COLLECTION_FINDING, manuscript: "m", key: "f2", page: Some("p1"), body: bad }, &who).unwrap();
        let d = read(&store, "m", "p1").unwrap();
        assert_eq!(d.texts.len(), 1);
        assert_eq!((d.texts[0].0.as_str(), d.texts[0].1.lines[0].text.as_str()), ("reading", "first line"));
        assert_eq!(d.findings.len(), 1);
        assert_eq!(d.problems.len(), 1, "a bad record is reported, not fatal");
        assert!(read(&store, "m", "p2").unwrap().texts.is_empty());
    }
}

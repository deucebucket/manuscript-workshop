//! Example add-on: a per-page checklist.
//!
//! One toggle per item in `settings.items`. The ticks of each page are stored as
//! one record in the add-on's own collection (`records:addon.checklist`), keyed by
//! the page id, so they survive restarts and reloads and show up in the event log.
//!
//! Build for the sandbox:
//!     cargo build --release --target wasm32-unknown-unknown
//! then copy `target/wasm32-unknown-unknown/release/addon_checklist.wasm` to
//! `<data_dir>/addons/checklist/checklist.wasm`, next to a copy of `addon.toml`.

use serde_json::{json, Value};
use ws_addon_sdk::{export_addon, Addon, Event, Host, Reply, UiNode};

const COLLECTION: &str = "addon.checklist";

#[derive(Default)]
pub struct Checklist {
    items: Vec<String>,
    manuscript: String,
    page: String,
    note: Option<String>,
}

export_addon!(Checklist);

impl Checklist {
    /// The ticks stored for the current page (an object of item -> bool).
    fn ticks(&mut self, host: &mut dyn Host) -> Value {
        let args = json!({"collection": COLLECTION, "manuscript": self.manuscript, "key": self.page});
        match host.call("records.get", args) {
            Ok(Value::Null) => json!({}),
            Ok(rec) => rec.get("body").and_then(|b| b.get("ticks")).cloned().unwrap_or_else(|| json!({})),
            Err(e) => {
                self.note = Some(e);
                json!({})
            }
        }
    }

    fn toggle(&mut self, item: &str, on: bool, host: &mut dyn Host) {
        if !self.items.iter().any(|i| i == item) {
            self.note = Some(format!("unknown item: {item}"));
            return;
        }
        let mut ticks = self.ticks(host);
        ticks[item] = Value::Bool(on);
        let args = json!({
            "collection": COLLECTION,
            "manuscript": self.manuscript,
            "page": self.page,
            "key": self.page,
            "body": {"ticks": ticks},
        });
        if let Err(e) = host.call("records.put", args) {
            self.note = Some(e);
        }
    }

    fn panel(&mut self, host: &mut dyn Host) -> Reply {
        let mut children = vec![UiNode::Heading { text: "Checklist".into() }];
        if self.page.is_empty() {
            children.push(UiNode::Label { text: "Open a page.".into() });
        } else {
            let ticks = self.ticks(host);
            let done = self.items.iter().filter(|i| ticks.get(i.as_str()) == Some(&Value::Bool(true))).count();
            for item in &self.items {
                let value = ticks.get(item).and_then(Value::as_bool).unwrap_or(false);
                children.push(UiNode::Toggle { id: item.clone(), label: item.replace(['_', '-'], " "), value });
            }
            let tone = if done == self.items.len() { "good" } else { "neutral" };
            children.push(UiNode::Badge { text: format!("{done} of {} done", self.items.len()), tone: tone.into() });
        }
        if let Some(n) = self.note.take() {
            children.push(UiNode::Label { text: n });
        }
        Reply { panel: Some(UiNode::Column { children }), ..Reply::default() }
    }
}

impl Addon for Checklist {
    fn handle(&mut self, event: Event, host: &mut dyn Host) -> Reply {
        match event {
            Event::Init { settings, .. } => {
                self.items = settings
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                self.panel(host)
            }
            Event::PageOpened { manuscript, page } => {
                (self.manuscript, self.page) = (manuscript, page);
                self.panel(host)
            }
            Event::UiEvent { id, value } => {
                self.toggle(&id, value.as_bool().unwrap_or(false), host);
                self.panel(host)
            }
            Event::RecordChanged { .. } => self.panel(host),
            Event::Shutdown => Reply::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A stand-in host that keeps records in memory, like the real one would.
    #[derive(Default)]
    struct FakeHost {
        records: HashMap<String, Value>,
    }

    impl Host for FakeHost {
        fn call(&mut self, func: &str, args: Value) -> Result<Value, String> {
            let key = args["key"].as_str().unwrap_or_default().to_string();
            match func {
                "records.get" => Ok(self.records.get(&key).map_or(Value::Null, |b| json!({"body": b}))),
                "records.put" => {
                    self.records.insert(key, args["body"].clone());
                    Ok(json!({"version": 1, "changed": true}))
                }
                _ => Err("unknown fn".into()),
            }
        }
    }

    fn texts(r: &Reply) -> String {
        format!("{:?}", r.panel)
    }

    #[test]
    fn ticks_are_stored_per_page() {
        let (mut a, mut h) = (Checklist::default(), FakeHost::default());
        let init = Event::Init { api: 0, addon: "checklist".into(), settings: json!({"items": ["read", "checked"]}), permissions: vec![] };
        assert!(texts(&a.handle(init, &mut h)).contains("Open a page"));
        a.handle(Event::PageOpened { manuscript: "m".into(), page: "p1".into() }, &mut h);
        let r = a.handle(Event::UiEvent { id: "read".into(), value: json!(true) }, &mut h);
        assert!(texts(&r).contains("1 of 2 done"), "{}", texts(&r));
        let r = a.handle(Event::PageOpened { manuscript: "m".into(), page: "p2".into() }, &mut h);
        assert!(texts(&r).contains("0 of 2 done"), "another page starts empty");
        assert_eq!(h.records["p1"], json!({"ticks": {"read": true}}));
    }

    #[test]
    fn unknown_items_are_refused() {
        let (mut a, mut h) = (Checklist::default(), FakeHost::default());
        a.handle(Event::Init { api: 0, addon: "checklist".into(), settings: json!({"items": ["x"]}), permissions: vec![] }, &mut h);
        a.handle(Event::PageOpened { manuscript: "m".into(), page: "p1".into() }, &mut h);
        let r = a.handle(Event::UiEvent { id: "nope".into(), value: json!(true) }, &mut h);
        assert!(texts(&r).contains("unknown item"));
        assert!(h.records.is_empty());
    }
}

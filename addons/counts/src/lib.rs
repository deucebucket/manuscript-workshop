//! Page counts: the first-party add-on behind the counts sheet. One stepper
//! per configured field (`settings.fields`); reads `counts.get`, writes
//! `counts.set`. Compiles natively (linked into the app via [`new_addon`])
//! and to `wasm32-unknown-unknown` (`counts.wasm`, via `export_addon!`).

use serde_json::{json, Value};
use ws_addon_sdk::{export_addon, Addon, Event, Host, Reply, UiNode};

const MAX_COUNT: i64 = 1_000_000;

#[derive(Default)]
pub struct Counts {
    fields: Vec<String>,
    manuscript: String,
    page: String,
    error: Option<String>,
}

/// The add-on's manifest, for hosts that link it in (first-party).
pub const MANIFEST: &str = include_str!("../addon.toml");

/// The add-on as a boxed trait object, for native linking.
pub fn new_addon() -> Box<dyn Addon> {
    Box::new(Counts::default())
}

export_addon!(Counts);

impl Counts {
    fn refresh(&mut self, host: &mut dyn Host) -> Reply {
        if self.page.is_empty() {
            return panel(vec![UiNode::Heading { text: "Counts".into() }, UiNode::Label { text: "Open a page to count.".into() }]);
        }
        let args = json!({"manuscript": self.manuscript, "page": self.page});
        let values = match host.call("counts.get", args) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                Value::Null
            }
        };
        let mut children = vec![UiNode::Heading { text: "Counts".into() }];
        for f in &self.fields {
            children.push(UiNode::Stepper {
                id: f.clone(),
                label: f.replace(['_', '-'], " "),
                value: values.get(f).and_then(Value::as_i64).unwrap_or(0),
                min: 0,
                max: MAX_COUNT,
            });
        }
        if let Some(e) = self.error.take() {
            children.push(UiNode::Label { text: e });
        }
        panel(children)
    }

    fn set(&mut self, field: &str, value: &Value, host: &mut dyn Host) {
        if !self.fields.iter().any(|f| f == field) {
            self.error = Some(format!("unknown field: {field}"));
            return;
        }
        if self.page.is_empty() {
            self.error = Some("open a page first".into());
            return;
        }
        let value = match value {
            Value::Null => Value::Null,
            v => match v.as_i64() {
                Some(n) => json!(n),
                None => {
                    self.error = Some(format!("{field}: not a whole number"));
                    return;
                }
            },
        };
        let args = json!({"manuscript": self.manuscript, "page": self.page, "field": field, "value": value});
        if let Err(e) = host.call("counts.set", args) {
            self.error = Some(e);
        }
    }
}

fn panel(children: Vec<UiNode>) -> Reply {
    Reply { panel: Some(UiNode::Column { children }), ..Reply::default() }
}

impl Addon for Counts {
    fn handle(&mut self, event: Event, host: &mut dyn Host) -> Reply {
        match event {
            Event::Init { settings, .. } => {
                self.fields = settings
                    .get("fields")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                self.refresh(host)
            }
            Event::PageOpened { manuscript, page } => {
                self.manuscript = manuscript;
                self.page = page;
                self.error = None;
                self.refresh(host)
            }
            Event::UiEvent { id, value } => {
                self.set(&id, &value, host);
                self.refresh(host)
            }
            Event::RecordChanged { .. } | Event::Shutdown => Reply::default(),
        }
    }
}

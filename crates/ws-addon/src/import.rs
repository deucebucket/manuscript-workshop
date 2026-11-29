//! The importer as add-ons see it: `import.preview`, `import.start` and
//! `discover.search`, served by a handle the embedding app supplies.
use crate::hostapi::HostApi;
use serde_json::{json, Value};
use ws_core::Author;

type Res = Result<Value, String>;

/// Previews an add-on may hold at once.
const MAX_OWN_PLANS: usize = 16;

/// What the embedding app provides: the importer behind the HTTP API, or any
/// other. Calls block until done. Plans live in the handle; it must only
/// start a plan for the `owner` that previewed it.
pub trait ImportHandle: Send + Sync {
    /// Read a link and keep the plan; returns `{"plan_id": .., "plan": ..}`.
    /// Only links: an add-on never names a path on this machine.
    fn preview(&self, owner: &str, input: &str) -> Res;
    /// Start the plan `plan_id` that `owner` previewed; returns `{"job": ..}`.
    /// `author` is the add-on's own identity, `on_behalf` the person it acts for.
    fn start(&self, owner: &str, plan_id: &str, edits: Value, author: &Author, on_behalf: Option<&str>) -> Res;
    /// Search the open catalogues; per-source results, errors included.
    fn search(&self, query: &str, source: Option<&str>, page: u32) -> Res;
}

fn text(args: &Value, k: &str) -> Option<String> {
    args.get(k).and_then(Value::as_str).map(String::from)
}

impl HostApi {
    /// `import.preview`, `import.start`, `discover.search`.
    pub(crate) fn import_call(&mut self, func: &str, args: &Value) -> Res {
        let perm = if func == "discover.search" { "read:discover" } else { "write:import" };
        self.need(perm)?;
        let handle = self.importer.clone().ok_or("import not available")?;
        let owner = format!("addon:{}", self.id);
        match func {
            "import.preview" => {
                let input = text(args, "input").filter(|s| !s.is_empty()).ok_or("missing argument: input")?;
                let out = handle.preview(&owner, &input)?;
                if let Some(id) = out.get("plan_id").and_then(Value::as_str) {
                    // The importer keeps few previews per caller (the oldest go first); so does this list.
                    if self.own_plans.len() >= MAX_OWN_PLANS {
                        self.own_plans.remove(0);
                    }
                    self.own_plans.push(id.to_string());
                }
                Ok(out)
            }
            "import.start" => {
                let id = text(args, "plan_id").filter(|s| !s.is_empty()).ok_or("missing argument: plan_id")?;
                if !self.own_plans.contains(&id) {
                    return Err("no such plan: preview it first (a plan can only be started by the add-on that previewed it)".into());
                }
                let edits = args.get("edits").cloned().unwrap_or_else(|| json!({}));
                let out = handle.start(&owner, &id, edits, &self.author(), self.on_behalf().as_deref())?;
                self.own_plans.retain(|p| *p != id);
                Ok(out)
            }
            _ => {
                let q = text(args, "q").filter(|s| !s.is_empty()).ok_or("missing argument: q")?;
                let page = args.get("page").and_then(Value::as_u64).unwrap_or(1).min(1000) as u32;
                handle.search(&q, text(args, "source").as_deref(), page)
            }
        }
    }
}

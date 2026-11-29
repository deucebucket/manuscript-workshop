//! The host functions an add-on can call, each checked against its granted permissions.
use crate::manifest::Manifest;
use serde_json::{json, Value};
use crate::import::ImportHandle;
use std::collections::BTreeSet;
use std::sync::Arc;
use ws_core::{Author, CountChange, COLLECTION_OVERLAY};
use ws_store::{PagePolicy, Precondition, RecordWrite, Store};

/// Where a dispatch happens: the page in view and the user who caused it.
/// Add-on writes are bound to this page and always authored by the add-on's
/// own agent identity (`agent:addon-<id>`); `user` is recorded as on-behalf-of.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub manuscript: String,
    pub page: String,
    /// The human whose action triggered the dispatch, if any.
    pub user: Option<Author>,
}

impl Ctx {
    /// A context with no page and no user.
    pub fn system() -> Ctx {
        Ctx { manuscript: String::new(), page: String::new(), user: None }
    }
}

/// One add-on's view of the host. Implements the SDK's `Host` for built-ins
/// and backs the `ws.call` import for wasm add-ons.
pub struct HostApi {
    store: Store,
    pub(crate) id: String,
    perms: BTreeSet<String>,
    settings: Value,
    ctx: Ctx,
    log: Vec<String>,
    pub(crate) importer: Option<Arc<dyn ImportHandle>>,
    /// Plan ids this add-on got from its own `import.preview`.
    pub(crate) own_plans: Vec<String>,
}

type Res = Result<Value, String>;

/// At most this many `log` lines are kept per event.
const MAX_LOG_LINES: usize = 200;

impl HostApi {
    /// `granted`: the effective permissions (see `approvals::resolve`), never the manifest's own request.
    pub fn new(store: Store, manifest: &Manifest, granted: Vec<String>, settings: Value) -> HostApi {
        HostApi {
            store,
            id: manifest.id.clone(),
            perms: granted.into_iter().collect(),
            settings,
            ctx: Ctx::system(),
            log: Vec::new(),
            importer: None,
            own_plans: Vec::new(),
        }
    }

    /// The importer behind `import.*` and `discover.search`; without one they answer "import not available".
    pub fn set_importer(&mut self, importer: Option<Arc<dyn ImportHandle>>) {
        self.importer = importer;
    }

    pub fn set_ctx(&mut self, ctx: Ctx) {
        self.ctx = ctx;
    }

    /// Lines the add-on logged since the last call.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    pub(crate) fn need(&self, perm: &str) -> Result<(), String> {
        if self.perms.contains(perm) { Ok(()) } else { Err(format!("permission denied: {perm}")) }
    }

    fn own_collection(&self) -> String {
        format!("addon.{}", self.id)
    }

    fn check_collection(&self, args: &Value) -> Result<String, String> {
        let c = str_arg(args, "collection")?;
        if c != self.own_collection() {
            return Err(format!("collection must be {}", self.own_collection()));
        }
        Ok(c)
    }

    pub(crate) fn author(&self) -> Author {
        Author::Agent(format!("addon-{}", self.id))
    }

    pub(crate) fn on_behalf(&self) -> Option<String> {
        self.ctx.user.as_ref().map(|u| u.to_string())
    }

    /// The (manuscript, page) a write may touch: the dispatch context's page.
    /// Args naming another page are refused; with no page in context the
    /// add-on needs `write:any-page` and must name the page.
    fn write_target(&self, args: &Value) -> Result<(String, String), String> {
        const OUT: &str = "write outside the current page";
        if self.perms.contains("write:any-page") {
            return self.ms_page(args);
        }
        let (am, ap) = (opt_str(args, "manuscript"), opt_str(args, "page"));
        if self.ctx.page.is_empty() {
            return Err(OUT.into());
        }
        if am.is_some_and(|m| m != self.ctx.manuscript) || ap.is_some_and(|p| p != self.ctx.page) {
            return Err(OUT.into());
        }
        Ok((self.ctx.manuscript.clone(), self.ctx.page.clone()))
    }

    fn ms_page(&self, args: &Value) -> Result<(String, String), String> {
        let m = opt_str(args, "manuscript").unwrap_or_else(|| self.ctx.manuscript.clone());
        let p = opt_str(args, "page").unwrap_or_else(|| self.ctx.page.clone());
        if m.is_empty() || p.is_empty() {
            return Err("manuscript and page are required".into());
        }
        Ok((m, p))
    }

    fn fields(&self) -> Vec<String> {
        self.settings.get("fields").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
    }

    /// Run one host function.
    pub fn call(&mut self, func: &str, args: Value) -> Res {
        let e = |x: ws_store::StoreError| x.to_string();
        match func {
            "host.info" => Ok(json!({"api": ws_addon_sdk::API_VERSION, "addon": self.id, "permissions": self.perms})),
            "log" => {
                let line = args.get("msg").and_then(Value::as_str).or_else(|| args.as_str()).unwrap_or_default();
                // Cap the lines kept per event; note the truncation once.
                match self.log.len().cmp(&MAX_LOG_LINES) {
                    std::cmp::Ordering::Less => self.log.push(line.chars().take(1000).collect()),
                    std::cmp::Ordering::Equal => self.log.push(format!("(log truncated: more than {MAX_LOG_LINES} lines in one event)")),
                    std::cmp::Ordering::Greater => {}
                }
                Ok(Value::Null)
            }
            "page.get" => {
                self.need("read:pages")?;
                let (m, p) = self.ms_page(&args)?;
                match self.store.get_page(&m, &p).map_err(e)? {
                    Some(pg) => Ok(page_json(&pg)),
                    None => Err(format!("no such page: {m}/{p}")),
                }
            }
            "pages.list" => {
                self.need("read:pages")?;
                let m = opt_str(&args, "manuscript").unwrap_or_else(|| self.ctx.manuscript.clone());
                Ok(Value::Array(self.store.list_pages(&m).map_err(e)?.iter().map(page_json).collect()))
            }
            "counts.get" => {
                self.need("read:counts")?;
                let (m, p) = self.ms_page(&args)?;
                let mut out: serde_json::Map<String, Value> = self.fields().into_iter().map(|f| (f, Value::Null)).collect();
                for c in self.store.page_counts(&m, &p).map_err(e)? {
                    out.insert(c.field, c.value.map_or(Value::Null, Value::from));
                }
                Ok(Value::Object(out))
            }
            "counts.set" => {
                self.need("write:counts")?;
                let (m, p) = self.write_target(&args)?;
                let field = str_arg(&args, "field")?;
                if !self.fields().contains(&field) {
                    return Err(format!("field not configured for this add-on: {field}"));
                }
                let value = match args.get("value") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_i64().ok_or("value must be a whole number or null")?),
                };
                let change = CountChange { field, value, note: None, data: None };
                let ev = self.store.set_counts_for(&m, &p, &[change], &self.author(), self.on_behalf().as_deref()).map_err(e)?;
                Ok(json!({"changed": ev.is_some()}))
            }
            "overlay.meta" => {
                self.need("read:overlays")?;
                let (m, p) = self.ms_page(&args)?;
                let meta = self.store.list_page_record_meta(COLLECTION_OVERLAY, &m, &p, &["label"], &["items"]).map_err(e)?;
                serde_json::to_value(meta).map_err(|x| x.to_string())
            }
            "records.get" => {
                self.need(&format!("read:records:{}", self.own_collection()))?;
                let c = self.check_collection(&args)?;
                let m = opt_str(&args, "manuscript").unwrap_or_else(|| self.ctx.manuscript.clone());
                let rec = self.store.get_record(&c, &m, &str_arg(&args, "key")?).map_err(e)?;
                Ok(rec.filter(|r| !r.deleted).map_or(Value::Null, |r| serde_json::to_value(r).unwrap_or(Value::Null)))
            }
            "records.put" => {
                self.need(&format!("write:records:{}", self.own_collection()))?;
                let c = self.check_collection(&args)?;
                let (m, target_page) = self.write_target(&args)?;
                let key = str_arg(&args, "key")?;
                // The page check is a precondition of the write itself (one
                // transaction): the record must be new or already on the target
                // page, unless the add-on holds `write:any-page`.
                let any = self.perms.contains("write:any-page");
                let pre = Precondition { page: if any { PagePolicy::Any } else { PagePolicy::MustBe(Some(target_page.clone())) }, version: None };
                let page = Some(target_page.clone());
                let mut body = args.get("body").cloned().unwrap_or(Value::Null);
                if let (Some(u), Some(o)) = (self.on_behalf(), body.as_object_mut()) {
                    o.insert("on_behalf_of".into(), Value::String(u));
                }
                let kept = if any && opt_str(&args, "page").is_none() {
                    self.store.record_history(&c, &m, &key).map_err(e)?.pop().map(|r| r.page)
                } else {
                    None
                };
                let page = kept.unwrap_or(page);
                let w = RecordWrite { collection: &c, manuscript: &m, key: &key, page: page.as_deref(), body };
                let (rec, ev) = self.store.put_record_if(&w, &self.author(), &pre).map_err(|x| match x {
                    ws_store::StoreError::Conflict(_) => "write outside the current page".to_string(),
                    other => other.to_string(),
                })?;
                Ok(json!({"version": rec.version, "changed": ev.is_some()}))
            }
            "import.preview" | "import.start" | "discover.search" => self.import_call(func, &args),
            _ => Err("unknown fn".into()),
        }
    }
}

impl ws_addon_sdk::Host for HostApi {
    fn call(&mut self, func: &str, args: Value) -> Res {
        HostApi::call(self, func, args)
    }
}

fn opt_str(args: &Value, k: &str) -> Option<String> {
    args.get(k).and_then(Value::as_str).map(String::from)
}

fn str_arg(args: &Value, k: &str) -> Result<String, String> {
    opt_str(args, k).filter(|s| !s.is_empty()).ok_or_else(|| format!("missing argument: {k}"))
}

fn page_json(p: &ws_core::Page) -> Value {
    json!({"manuscript": p.manuscript, "page": p.page, "label": p.label, "order": p.order, "width": p.image.width, "height": p.image.height})
}

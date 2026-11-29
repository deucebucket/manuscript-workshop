//! Loading, approving, dispatching and hot-reloading add-ons.
use crate::approvals::{resolve, Approvals, Resolved};
use crate::hostapi::{Ctx, HostApi};
use crate::import::ImportHandle;
use crate::manifest::{Manifest, ManifestError};
use crate::wasm::{Limits, Runtime, WasmInstance};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ws_addon_sdk::{Addon, Event, Reply, ToolCommand, UiNode};
use ws_store::Store;

#[derive(Debug, thiserror::Error)]
pub enum AddonError {
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    #[error("add-on {0:?} is already loaded")]
    Duplicate(String),
    #[error("no such add-on: {0}")]
    Unknown(String),
    #[error("add-on {id} is disabled: {msg}")]
    Disabled { id: String, msg: String },
    #[error("add-on {0} is waiting for approval")]
    Pending(String),
    #[error("add-on {id} failed: {msg}")]
    Failed { id: String, msg: String },
    #[error("cannot load add-on: {0}")]
    Load(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Builtin,
    Wasm,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    Failed(String),
    /// Not approved (new, or its wasm changed): not instantiated, gets no events.
    PendingApproval { requested: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AddonStatus {
    pub id: String,
    pub name: String,
    pub version: String,
    pub origin: Origin,
    pub status: Status,
    /// sha256 of the wasm (what an approval is bound to); `None` for built-ins.
    pub sha256: Option<String>,
    /// Everything the manifest asks for.
    pub requested: Vec<String>,
    /// What it actually has: requested and approved.
    pub granted: Vec<String>,
    /// Requested but not approved.
    pub missing: Vec<String>,
}

enum Runner {
    None,
    Builtin(Box<dyn Addon>, Box<HostApi>),
    Wasm(Box<WasmInstance>),
}

struct Entry {
    manifest: Manifest,
    settings: Value,
    runner: Runner,
    status: Status,
    panel: Option<UiNode>,
    /// Commands from the latest reply that had any (only with `ui:tool`).
    commands: Vec<ToolCommand>,
    /// Directory and wasm sha256 of a sandboxed add-on (for hot reload).
    source: Option<(PathBuf, String)>,
    resolved: Resolved,
}

/// All loaded add-ons.
pub struct AddonHost {
    store: Store,
    limits: Limits,
    runtime: Option<Runtime>,
    modules: HashMap<String, wasmtime::Module>,
    addons: BTreeMap<String, Entry>,
    /// The latest approvals handed in; hot reload judges new hashes against them.
    approvals: Approvals,
    /// Handed to every add-on's host API, present and future.
    importer: Option<Arc<dyn ImportHandle>>,
}

fn sha_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn read_wasm(manifest: &Manifest, dir: &Path) -> Result<(Vec<u8>, String), AddonError> {
    let entry = manifest.entry.as_deref().ok_or_else(|| AddonError::Load("manifest has no entry".into()))?;
    let bytes = std::fs::read(dir.join(entry)).map_err(|e| AddonError::Load(format!("{entry}: {e}")))?;
    let sha = sha_hex(&bytes);
    Ok((bytes, sha))
}

/// A manifest and the hash of its wasm, read without compiling or running anything.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub sha256: String,
}

impl Candidate {
    pub fn read(dir: &Path) -> Result<Candidate, AddonError> {
        let text = std::fs::read_to_string(dir.join("addon.toml")).map_err(|e| AddonError::Load(format!("{}: {e}", dir.display())))?;
        let manifest = Manifest::parse(&text)?;
        let (_, sha256) = read_wasm(&manifest, dir)?;
        Ok(Candidate { dir: dir.to_path_buf(), manifest, sha256 })
    }

    /// Every `*/addon.toml` under `root`, sorted by directory.
    pub fn scan(root: &Path) -> Vec<(PathBuf, Result<Candidate, AddonError>)> {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("addon.toml").is_file()).collect();
        dirs.sort();
        dirs.into_iter().map(|d| { let r = Candidate::read(&d); (d, r) }).collect()
    }
}

impl AddonHost {
    pub fn new(store: Store) -> AddonHost {
        AddonHost::with_limits(store, Limits::default())
    }

    pub fn with_limits(store: Store, limits: Limits) -> AddonHost {
        AddonHost { store, limits, runtime: None, modules: HashMap::new(), addons: BTreeMap::new(), approvals: Approvals::default(), importer: None }
    }

    /// Give add-ons the importer behind `import.preview`, `import.start` and
    /// `discover.search` (each still needs its permission). Without one those
    /// functions answer "import not available".
    pub fn set_importer(&mut self, importer: Arc<dyn ImportHandle>) {
        for e in self.addons.values_mut() {
            match &mut e.runner {
                Runner::Builtin(_, api) => api.set_importer(Some(importer.clone())),
                Runner::Wasm(w) => w.api_mut().set_importer(Some(importer.clone())),
                Runner::None => {}
            }
        }
        self.importer = Some(importer);
    }

    /// Link an in-process first-party add-on and send it `Init`. Built-ins are
    /// approved implicitly with what their bundled manifest declares (through
    /// the same intersection as every other add-on). Returns its id.
    pub fn add_builtin(&mut self, manifest: Manifest, addon: Box<dyn Addon>) -> Result<String, AddonError> {
        self.add_builtin_with(manifest, None, addon)
    }

    /// Like [`add_builtin`](Self::add_builtin), with settings merged over the manifest's.
    pub fn add_builtin_with(&mut self, manifest: Manifest, overrides: Option<Value>, addon: Box<dyn Addon>) -> Result<String, AddonError> {
        manifest.validate()?;
        self.check_free(&manifest.id)?;
        let settings = manifest.settings_json(overrides.as_ref());
        let (implicit, sha) = Approvals::builtin(&manifest);
        let resolved = resolve(&manifest, &sha, &implicit);
        let mut api = HostApi::new(self.store.clone(), &manifest, resolved.granted.clone(), settings.clone());
        api.set_importer(self.importer.clone());
        let entry = Entry { manifest, settings, runner: Runner::Builtin(addon, Box::new(api)), status: Status::Active, panel: None, commands: Vec::new(), source: None, resolved };
        self.install(entry)
    }

    /// Load the sandboxed add-on in `dir` (`addon.toml` and its `.wasm`) if
    /// `approvals` approve this id and hash; otherwise register it as
    /// `PendingApproval` without instantiating it.
    pub fn add_wasm(&mut self, dir: &Path, approvals: &Approvals) -> Result<String, AddonError> {
        self.add_wasm_with(dir, None, approvals)
    }

    /// Like [`add_wasm`](Self::add_wasm), with settings merged over the manifest's.
    pub fn add_wasm_with(&mut self, dir: &Path, overrides: Option<Value>, approvals: &Approvals) -> Result<String, AddonError> {
        self.approvals = approvals.clone();
        let text = std::fs::read_to_string(dir.join("addon.toml")).map_err(|e| AddonError::Load(format!("{}: {e}", dir.display())))?;
        let manifest = Manifest::parse(&text)?;
        self.check_free(&manifest.id)?;
        let settings = manifest.settings_json(overrides.as_ref());
        let (bytes, sha) = read_wasm(&manifest, dir)?;
        let resolved = resolve(&manifest, &sha, approvals);
        let source = Some((dir.to_path_buf(), sha.clone()));
        if !resolved.approved {
            let status = Status::PendingApproval { requested: manifest.granted() };
            return self.install_inert(Entry { manifest, settings, runner: Runner::None, status, panel: None, commands: Vec::new(), source, resolved });
        }
        let runner = self.instantiate(&manifest, &bytes, &sha, &settings, &resolved.granted)?;
        self.install(Entry { manifest, settings, runner, status: Status::Active, panel: None, commands: Vec::new(), source, resolved })
    }

    /// Load every `*/addon.toml` under `dir`. One that fails to load is
    /// reported and does not stop the others.
    pub fn discover(&mut self, dir: &Path, approvals: &Approvals) -> Vec<(PathBuf, Result<String, AddonError>)> {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("addon.toml").is_file()).collect();
        dirs.sort();
        dirs.into_iter().map(|d| { let r = self.add_wasm(&d, approvals); (d, r) }).collect()
    }

    pub fn list(&self) -> Vec<AddonStatus> {
        self.addons
            .values()
            .map(|e| AddonStatus {
                id: e.manifest.id.clone(),
                name: e.manifest.name.clone(),
                version: e.manifest.version.clone(),
                origin: if e.source.is_some() { Origin::Wasm } else { Origin::Builtin },
                status: e.status.clone(),
                sha256: e.source.as_ref().map(|(_, s)| s.clone()),
                requested: e.manifest.granted(),
                granted: e.resolved.granted.clone(),
                missing: e.resolved.missing.clone(),
            })
            .collect()
    }

    pub fn manifest(&self, id: &str) -> Option<&Manifest> {
        self.addons.get(id).map(|e| &e.manifest)
    }

    /// The latest panel an add-on replied with.
    pub fn panel(&self, id: &str) -> Option<UiNode> {
        self.addons.get(id)?.panel.clone()
    }

    /// The commands an add-on offers (empty unless it holds `ui:tool`).
    pub fn commands(&self, id: &str) -> Vec<ToolCommand> {
        self.addons.get(id).map(|e| e.commands.clone()).unwrap_or_default()
    }

    /// Send an event. A failure disables the add-on (status `Failed`); a
    /// pending one is refused without running anything.
    pub fn dispatch(&mut self, id: &str, event: Event, ctx: Ctx) -> Result<Reply, AddonError> {
        let e = self.addons.get_mut(id).ok_or_else(|| AddonError::Unknown(id.into()))?;
        run(e, &event, ctx)
    }

    /// Adopt a new approval list: sandboxed add-ons that are now approved (or
    /// whose granted set changed, or that were revoked) are rebuilt. Returns their ids.
    pub fn apply_approvals(&mut self, approvals: &Approvals) -> Vec<String> {
        self.approvals = approvals.clone();
        let ids: Vec<String> = self.addons.iter().filter(|(_, e)| e.source.is_some()).map(|(k, _)| k.clone()).collect();
        ids.into_iter().filter(|id| self.rebuild(id, false)).collect()
    }

    /// Re-evaluate sandboxed add-ons whose `.wasm` changed on disk. A changed
    /// hash is a new add-on to the approvals: the old instance gets `Shutdown`
    /// and the new one is loaded only if its hash is approved, else it stays
    /// pending. Returns the ids that were reloaded.
    pub fn poll_reload(&mut self) -> Vec<String> {
        let ids: Vec<String> = self.addons.iter().filter(|(_, e)| e.source.is_some()).map(|(k, _)| k.clone()).collect();
        ids.into_iter().filter(|id| self.rebuild(id, true)).collect()
    }

    /// Bring one sandboxed add-on in line with the file on disk and the
    /// approvals; returns whether anything was rebuilt.
    fn rebuild(&mut self, id: &str, skip_unreadable: bool) -> bool {
        let Some((dir, old_sha)) = self.addons[id].source.clone() else { return false };
        let manifest = self.addons[id].manifest.clone();
        let read = read_wasm(&manifest, &dir);
        let (bytes, sha) = match &read {
            Ok((b, s)) => (b.as_slice(), s.clone()),
            Err(_) if skip_unreadable => return false,
            Err(_) => (&[][..], old_sha.clone()),
        };
        let resolved = resolve(&manifest, &sha, &self.approvals);
        if sha == old_sha && resolved == self.addons[id].resolved {
            return false;
        }
        let _ = self.dispatch(id, Event::Shutdown, Ctx::system());
        let settings = self.addons[id].settings.clone();
        let outcome = if !resolved.approved { Ok(None) } else { self.instantiate(&manifest, bytes, &sha, &settings, &resolved.granted).map(Some) };
        let e = self.addons.get_mut(id).expect("entry exists");
        e.panel = None;
        e.commands.clear();
        e.source = Some((dir, sha));
        e.resolved = resolved;
        match outcome {
            Ok(Some(runner)) => {
                e.runner = runner;
                e.status = Status::Active;
                let _ = self.send_init(id);
            }
            Ok(None) => {
                e.runner = Runner::None;
                e.status = Status::PendingApproval { requested: manifest.granted() };
            }
            Err(err) => {
                e.runner = Runner::None;
                e.status = Status::Failed(err.to_string());
            }
        }
        true
    }

    fn check_free(&self, id: &str) -> Result<(), AddonError> {
        if self.addons.contains_key(id) { Err(AddonError::Duplicate(id.into())) } else { Ok(()) }
    }

    fn install_inert(&mut self, entry: Entry) -> Result<String, AddonError> {
        let id = entry.manifest.id.clone();
        self.addons.insert(id.clone(), entry);
        Ok(id)
    }

    fn install(&mut self, entry: Entry) -> Result<String, AddonError> {
        let id = self.install_inert(entry)?;
        // A failing Init leaves the add-on registered as Failed.
        let _ = self.send_init(&id);
        Ok(id)
    }

    fn send_init(&mut self, id: &str) -> Result<Reply, AddonError> {
        let e = &self.addons[id];
        let init = Event::Init { api: ws_addon_sdk::API_VERSION, addon: id.into(), settings: e.settings.clone(), permissions: e.resolved.granted.clone() };
        self.dispatch(id, init, Ctx::system())
    }

    fn instantiate(&mut self, manifest: &Manifest, bytes: &[u8], sha: &str, settings: &Value, granted: &[String]) -> Result<Runner, AddonError> {
        if self.runtime.is_none() {
            self.runtime = Some(Runtime::new().map_err(AddonError::Load)?);
        }
        let engine = self.runtime.as_ref().expect("runtime").engine.clone();
        if !self.modules.contains_key(sha) {
            let m = wasmtime::Module::new(&engine, bytes).map_err(|e| AddonError::Load(format!("{e:#}")))?;
            self.modules.insert(sha.to_string(), m);
        }
        let mut api = HostApi::new(self.store.clone(), manifest, granted.to_vec(), settings.clone());
        api.set_importer(self.importer.clone());
        let inst = WasmInstance::new(&engine, &self.modules[sha], api, self.limits).map_err(AddonError::Load)?;
        Ok(Runner::Wasm(Box::new(inst)))
    }
}

fn run(e: &mut Entry, event: &Event, ctx: Ctx) -> Result<Reply, AddonError> {
    let id = e.manifest.id.clone();
    match &e.status {
        Status::Failed(msg) => return Err(AddonError::Disabled { id, msg: msg.clone() }),
        Status::PendingApproval { .. } => return Err(AddonError::Pending(id)),
        Status::Active => {}
    }
    let out: Result<Reply, String> = match &mut e.runner {
        Runner::None => Err("no instance".into()),
        Runner::Builtin(addon, api) => {
            api.set_ctx(ctx);
            catch_unwind(AssertUnwindSafe(|| {
                let mut r = addon.handle(event.clone(), &mut **api);
                r.log.extend(api.take_log());
                r
            }))
            .map_err(|p| {
                p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_else(|| "panicked".into())
            })
        }
        Runner::Wasm(w) => w.dispatch(event, ctx),
    };
    match out {
        Ok(reply) => {
            // A panel needs `ui:panel`, like commands need `ui:tool`; without it none is kept or drawn.
            if reply.panel.is_some() && e.resolved.granted.iter().any(|p| p == "ui:panel") {
                e.panel = reply.panel.clone();
            }
            if let Some(cmds) = &reply.commands {
                e.commands = if e.resolved.granted.iter().any(|p| p == "ui:tool") { valid_commands(cmds) } else { Vec::new() };
            }
            Ok(reply)
        }
        Err(msg) => {
            e.status = Status::Failed(msg.clone());
            Err(AddonError::Failed { id, msg })
        }
    }
}

/// At most this many commands per add-on.
const MAX_COMMANDS: usize = 32;

/// Well-formed commands only: id 1-40 of `a-z 0-9 . _ -`, unique, a label of 1-80 characters,
/// short shortcut and context strings.
fn valid_commands(cmds: &[ToolCommand]) -> Vec<ToolCommand> {
    let id_ok = |id: &str| (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'));
    let mut out: Vec<ToolCommand> = Vec::new();
    for c in cmds {
        let label = c.label.trim();
        let short = |s: &Option<String>| s.as_ref().is_none_or(|s| s.len() <= 40);
        if out.len() < MAX_COMMANDS && id_ok(&c.id) && !label.is_empty() && label.chars().count() <= 80 && !label.contains(['\n', '\0']) && short(&c.shortcut) && short(&c.context) && out.iter().all(|o| o.id != c.id) {
            out.push(ToolCommand { label: label.to_string(), ..c.clone() });
        }
    }
    out
}

//! Add-ons in the native app: first-party ones linked in (same API as sandboxed ones), WASM
//! add-ons from `<data_dir>/addons/*/addon.toml`, their panels drawn from the declarative UI tree,
//! and UI events sent back with the person at the keyboard recorded as on-behalf-of.
//!
//! A sandboxed add-on only runs once approved. An unapproved one (new, changed or asking for more)
//! gets an approval card listing what it wants in plain words; the Approve button on that card is
//! the only place in the app that writes `approvals.toml`.
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use ws_addon::{describe_permission, AddonHost, AddonStatus, Approvals, Ctx, Manifest, Status};
use ws_addon_sdk::{Event, UiNode};
use ws_core::Author;
use ws_store::Store;

const RELOAD_EVERY: Duration = Duration::from_secs(2);

pub struct Addons {
    host: AddonHost,
    user: Author,
    page: Option<(String, String)>,
    dir: Option<PathBuf>,
    last_reload: Instant,
    approvals: Approvals,
    approvals_path: PathBuf,
    /// Add-ons the person chose to keep disabled (this session; they stay pending).
    kept_disabled: HashSet<String>,
    pub errors: Vec<String>,
}

impl Addons {
    /// `counts_fields`: the counts add-on's fields (from the config's `[counts] fields`).
    /// `approvals_path`: `approvals.toml` beside the config file.
    pub fn new(store: Store, user: Author, counts_fields: Vec<String>, dir: Option<PathBuf>, approvals_path: PathBuf) -> Addons {
        let mut host = AddonHost::new(store);
        let mut errors = Vec::new();
        let approvals = Approvals::load(&approvals_path).unwrap_or_else(|e| {
            errors.push(format!("{e} (no add-on is approved)"));
            Approvals::default()
        });
        match Manifest::parse(addon_counts::MANIFEST) {
            Ok(m) => {
                if let Err(e) = host.add_builtin_with(m, Some(json!({ "fields": counts_fields })), addon_counts::new_addon()) {
                    errors.push(format!("counts: {e}"));
                }
            }
            Err(e) => errors.push(format!("counts manifest: {e}")),
        }
        if let Some(d) = dir.as_ref().filter(|d| d.is_dir()) {
            for (path, r) in host.discover(d, &approvals) {
                if let Err(e) = r {
                    errors.push(format!("{}: {e}", path.display()));
                }
            }
        }
        Addons { host, user, page: None, dir, last_reload: Instant::now(), approvals, approvals_path, kept_disabled: HashSet::new(), errors }
    }

    /// Approve everything the add-on requests: write `approvals.toml`, then load it. The only
    /// approval path in the app; it runs from the Approve button.
    pub fn approve(&mut self, id: &str) -> Result<(), String> {
        let status = self.host.list().into_iter().find(|s| s.id == id).ok_or_else(|| format!("no such add-on: {id}"))?;
        let sha = status.sha256.ok_or("built-in add-ons need no approval")?;
        let manifest = self.host.manifest(id).ok_or_else(|| format!("no such add-on: {id}"))?.clone();
        let now = ws_core::now_ms();
        let mut next = self.approvals.clone();
        next.approve(&manifest, &sha, None, now).map_err(|e| e.to_string())?;
        next.save(&self.approvals_path).map_err(|e| e.to_string())?;
        self.approvals = next;
        self.host.apply_approvals(&self.approvals);
        if let Some((m, p)) = self.page.clone() {
            let ev = Event::PageOpened { manuscript: m, page: p };
            let _ = self.host.dispatch(id, ev, self.ctx(false));
        }
        Ok(())
    }

    fn ctx(&self, by_user: bool) -> Ctx {
        let (m, p) = self.page.clone().unwrap_or_default();
        Ctx { manuscript: m, page: p, user: by_user.then(|| self.user.clone()) }
    }

    /// Tell every add-on which page is in view.
    pub fn set_page(&mut self, manuscript: &str, page: &str) {
        let id = (manuscript.to_string(), page.to_string());
        if self.page.as_ref() == Some(&id) {
            return;
        }
        self.page = Some(id);
        for s in self.host.list().into_iter().filter(|s| !matches!(s.status, Status::PendingApproval { .. })) {
            let ev = Event::PageOpened { manuscript: manuscript.into(), page: page.into() };
            if let Err(e) = self.host.dispatch(&s.id, ev, self.ctx(false)) {
                self.errors.push(format!("{}: {e}", s.id));
            }
        }
    }

    /// The panels, one collapsible section per add-on.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if self.dir.is_some() && self.last_reload.elapsed() > RELOAD_EVERY {
            self.last_reload = Instant::now();
            let reloaded = self.host.poll_reload();
            if !reloaded.is_empty() {
                // A fresh instance needs the page again.
                if let Some((m, p)) = self.page.take() {
                    self.set_page(&m, &p);
                }
            }
        }
        let mut events: Vec<(String, String, Value)> = Vec::new();
        let mut to_approve: Vec<String> = Vec::new();
        for s in self.host.list() {
            let asks = matches!(s.status, Status::PendingApproval { .. }) || !s.missing.is_empty();
            if asks && !self.kept_disabled.contains(&s.id) {
                match approval_card(ui, &s) {
                    Some(true) => to_approve.push(s.id.clone()),
                    Some(false) => {
                        self.kept_disabled.insert(s.id.clone());
                    }
                    None => {}
                }
            }
            if matches!(s.status, Status::PendingApproval { .. }) {
                continue;
            }
            egui::CollapsingHeader::new(format!("{} {}", s.name, s.version)).id_salt(("addon", &s.id)).default_open(true).show(ui, |ui| {
                if let Status::Failed(e) = &s.status {
                    ui.colored_label(egui::Color32::from_rgb(230, 120, 90), format!("stopped: {e}"));
                    return;
                }
                match self.host.panel(&s.id) {
                    Some(node) => ui.push_id(&s.id, |ui| draw(ui, &node, &mut |id, v| events.push((s.id.clone(), id, v)))).inner,
                    None => {
                        ui.weak("no panel");
                    }
                }
            });
        }
        for id in to_approve {
            if let Err(e) = self.approve(&id) {
                self.errors.push(format!("{id}: {e}"));
            }
        }
        for (addon, id, value) in events {
            if let Err(e) = self.host.dispatch(&addon, Event::UiEvent { id, value }, self.ctx(true)) {
                self.errors.push(format!("{addon}: {e}"));
            }
        }
        for e in self.errors.iter().rev().take(3) {
            ui.colored_label(egui::Color32::from_rgb(230, 120, 90), e);
        }
    }
}

/// What an add-on wants, in plain words, with Approve / Keep disabled. `Some(true)` = approve,
/// `Some(false)` = keep disabled.
fn approval_card(ui: &mut egui::Ui, s: &AddonStatus) -> Option<bool> {
    let pending = matches!(s.status, Status::PendingApproval { .. });
    let (wants, title) = if pending { (&s.requested, "wants to run") } else { (&s.missing, "asks for more than you approved") };
    let mut answer = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.strong(format!("{} {} {title}", s.name, s.version));
        ui.label("It will be able to:");
        for p in wants {
            ui.label(format!("  • {}", describe_permission(p)));
        }
        ui.horizontal(|ui| {
            if ui.button("Approve").clicked() {
                answer = Some(true);
            }
            if ui.button("Keep disabled").clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

/// Draw a UI tree; `emit(id, value)` is called for each interaction.
fn draw(ui: &mut egui::Ui, node: &UiNode, emit: &mut dyn FnMut(String, Value)) {
    match node {
        UiNode::Column { children } => {
            ui.vertical(|ui| children.iter().for_each(|c| draw(ui, c, emit)));
        }
        UiNode::Row { children } => {
            ui.horizontal_wrapped(|ui| children.iter().for_each(|c| draw(ui, c, emit)));
        }
        UiNode::Heading { text } => {
            ui.strong(text);
        }
        UiNode::Label { text } => {
            ui.label(text);
        }
        UiNode::Badge { text, tone } => {
            let c = match tone.as_str() {
                "good" | "ok" | "passed" => egui::Color32::from_rgb(110, 190, 120),
                "bad" | "error" | "failed" => egui::Color32::from_rgb(230, 110, 90),
                "warn" | "warning" => egui::Color32::from_rgb(230, 180, 80),
                _ => egui::Color32::GRAY,
            };
            ui.colored_label(c, format!("● {text}"));
        }
        UiNode::Stepper { id, label, value, min, max } => {
            ui.horizontal(|ui| {
                let mut v = *value;
                if ui.small_button("−").clicked() {
                    v -= 1;
                }
                ui.add(egui::DragValue::new(&mut v).range(*min..=*max));
                if ui.small_button("+").clicked() {
                    v += 1;
                }
                ui.label(label);
                let v = v.clamp(*min, *max);
                if v != *value {
                    emit(id.clone(), json!(v));
                }
            });
        }
        UiNode::Button { id, label } => {
            if ui.button(label).clicked() {
                emit(id.clone(), Value::Null);
            }
        }
        UiNode::Toggle { id, label, value } => {
            let mut v = *value;
            if ui.checkbox(&mut v, label).changed() {
                emit(id.clone(), json!(v));
            }
        }
        UiNode::TextInput { id, label, value } => {
            ui.horizontal(|ui| {
                ui.label(label);
                let mut v = value.clone();
                let r = ui.text_edit_singleline(&mut v);
                if r.lost_focus() && v != *value {
                    emit(id.clone(), json!(v));
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = "id = \"probe\"\nname = \"Probe\"\nversion = \"1\"\napi = 0\nentry = \"probe.wasm\"\n[permissions]\nwrite = [\"counts\"]\n";

    /// A module with no exports: it can be found and hashed, but never runs.
    fn setup() -> (tempfile::TempDir, Addons) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("addons").join("probe");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("addon.toml"), TOML).unwrap();
        std::fs::write(dir.join("probe.wasm"), b"\0asm\x01\0\0\0").unwrap();
        let store = Store::open(&root.path().join("w.db")).unwrap();
        let a = Addons::new(store, Author::User("reader".into()), vec![], Some(root.path().join("addons")), root.path().join("approvals.toml"));
        (root, a)
    }

    fn probe(a: &Addons) -> AddonStatus {
        a.host.list().into_iter().find(|s| s.id == "probe").unwrap()
    }

    #[test]
    fn unapproved_addon_waits_and_approve_is_the_only_way_in() {
        let (root, mut a) = setup();
        assert!(matches!(probe(&a).status, Status::PendingApproval { .. }));
        a.set_page("m", "p");
        assert!(matches!(probe(&a).status, Status::PendingApproval { .. }), "a pending add-on gets no events");
        assert!(!root.path().join("approvals.toml").exists());
        a.approve("probe").unwrap();
        let saved = Approvals::load(&root.path().join("approvals.toml")).unwrap();
        assert_eq!(saved.get("probe").unwrap().permissions, vec!["write:counts"]);
        // It was loaded (and then failed, having no exports): no longer pending.
        assert!(matches!(probe(&a).status, Status::Failed(_)));
        assert!(a.approve("counts").is_err(), "built-ins need no approval");
        assert!(a.approve("nope").is_err());
    }

    #[test]
    fn approved_on_disk_loads_at_startup_and_changed_wasm_is_pending_again() {
        let (root, a) = setup();
        let c = ws_addon::Candidate::read(&root.path().join("addons").join("probe")).unwrap();
        let mut ap = Approvals::default();
        ap.approve(&c.manifest, &c.sha256, None, 1).unwrap();
        ap.save(&root.path().join("approvals.toml")).unwrap();
        drop(a);
        let store = Store::open(&root.path().join("w.db")).unwrap();
        let a = Addons::new(store.clone(), Author::User("reader".into()), vec![], Some(root.path().join("addons")), root.path().join("approvals.toml"));
        // Approved, so it was loaded; the export-less module is then refused outright.
        assert!(a.host.list().iter().all(|s| s.id != "probe"));
        assert!(a.errors.iter().any(|e| e.contains("probe")), "{:?}", a.errors);
        std::fs::write(root.path().join("addons/probe/probe.wasm"), b"\0asm\x01\0\0\0\0\x05\x04xxxx").unwrap();
        let a = Addons::new(store, Author::User("reader".into()), vec![], Some(root.path().join("addons")), root.path().join("approvals.toml"));
        assert!(matches!(probe(&a).status, Status::PendingApproval { .. }));
    }
}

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
use ws_addon_sdk::{Event, ToolCommand, UiNode};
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
    /// How many of `errors` went to the log already.
    logged: usize,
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
        Addons { host, user, page: None, dir, last_reload: Instant::now(), approvals, approvals_path, kept_disabled: HashSet::new(), errors, logged: 0 }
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

    /// Once per frame: pick up rebuilt `.wasm` files and report new errors to the log.
    pub fn tick(&mut self) {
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
        for e in &self.errors[self.logged.min(self.errors.len())..] {
            crate::applog::warn(format!("add-on {e}"));
        }
        self.logged = self.errors.len();
    }

    /// Whether an add-ons directory is watched for rebuilt `.wasm` files.
    pub fn watching(&self) -> bool {
        self.dir.is_some()
    }

    /// (id, name) of every add-on, for its panel.
    pub fn list(&self) -> Vec<(String, String)> {
        self.host.list().into_iter().map(|s| (s.id, s.name)).collect()
    }

    pub fn exists(&self, id: &str) -> bool {
        self.host.manifest(id).is_some()
    }

    /// Add-ons waiting for the person's decision (new, changed, or asking for more).
    pub fn pending(&self) -> Vec<String> {
        self.host.list().into_iter().filter(|s| (matches!(s.status, Status::PendingApproval { .. }) || !s.missing.is_empty()) && !self.kept_disabled.contains(&s.id)).map(|s| s.id).collect()
    }

    /// Every add-on command, as (add-on id, command).
    pub fn commands(&self) -> Vec<(String, ToolCommand)> {
        self.host.list().into_iter().filter(|s| s.status == Status::Active).flat_map(|s| self.host.commands(&s.id).into_iter().map(move |c| (s.id.clone(), c))).collect()
    }

    /// Run an add-on command: it gets a `ui_event` with the command id.
    pub fn invoke(&mut self, addon: &str, command: &str) {
        if let Err(e) = self.host.dispatch(addon, Event::UiEvent { id: command.into(), value: Value::Null }, self.ctx(true)) {
            self.errors.push(format!("{addon}: {e}"));
        }
    }

    /// One add-on's panel: its approval card when it asks for something, then its UI tree.
    pub fn panel_ui(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(s) = self.host.list().into_iter().find(|s| s.id == id) else {
            crate::widgets::empty_state(ui, egui_phosphor::regular::PUZZLE_PIECE, "Add-on not loaded", "It was removed or failed to load; see the Log.");
            return;
        };
        let pending = matches!(s.status, Status::PendingApproval { .. });
        let mut events: Vec<(String, Value)> = Vec::new();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let p = crate::theme::palette(ui);
            ui.label(egui::RichText::new(format!("{} {}", s.name, s.version)).color(p.text_muted.color()).size(crate::theme::tokens().typ.caption.size));
            if (pending || !s.missing.is_empty()) && !self.kept_disabled.contains(&s.id) {
                let changed = pending && self.approvals.get(&s.id).is_some();
                match approval_card(ui, &s, changed) {
                    Some(true) => {
                        if let Err(e) = self.approve(&s.id) {
                            self.errors.push(format!("{}: {e}", s.id));
                        }
                    }
                    Some(false) => {
                        self.kept_disabled.insert(s.id.clone());
                    }
                    None => {}
                }
            }
            if pending {
                if self.kept_disabled.contains(&s.id) {
                    crate::widgets::empty_state(ui, egui_phosphor::regular::SHIELD_CHECK, "Kept disabled", "It stays off for this session. Restart the app to be asked again.");
                }
                return;
            }
            if let Status::Failed(e) = &s.status {
                crate::widgets::error_state(ui, "This add-on stopped", e);
                return;
            }
            match self.host.panel(&s.id) {
                Some(node) => ui.push_id(&s.id, |ui| draw(ui, &node, &mut |id, v| events.push((id, v)))).inner,
                None => crate::widgets::empty_state(ui, egui_phosphor::regular::PUZZLE_PIECE, "Nothing to show yet", "The add-on has not drawn a panel for this page."),
            }
        });
        for (cid, value) in events {
            if let Err(e) = self.host.dispatch(id, Event::UiEvent { id: cid, value }, self.ctx(true)) {
                self.errors.push(format!("{id}: {e}"));
            }
        }
    }
}

/// A manifest name is free text from code that is not approved yet: one short plain line.
fn card_name(name: &str) -> String {
    const MAX: usize = 60;
    let one_line: String = name.chars().map(|c| if c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect();
    let one_line = one_line.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > MAX {
        let cut: String = one_line.chars().take(MAX - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        one_line
    }
}

/// What an add-on wants, in plain words, with Approve / Keep disabled. `Some(true)` = approve,
/// `Some(false)` = keep disabled.
fn approval_card(ui: &mut egui::Ui, s: &AddonStatus, changed: bool) -> Option<bool> {
    let pending = matches!(s.status, Status::PendingApproval { .. });
    let (wants, title) = match (pending, changed) {
        (true, true) => (&s.requested, "changed since you approved it and waits for approval again"),
        (true, false) => (&s.requested, "wants to run"),
        _ => (&s.missing, "asks for more than you approved"),
    };
    let mut answer = None;
    let t = crate::theme::tokens();
    let p = crate::theme::palette(ui);
    egui::Frame::NONE
        .fill(p.raised.color())
        .stroke(egui::Stroke::new(1.0, p.warning.color()))
        .corner_radius(egui::CornerRadius::same(t.radius.lg))
        .inner_margin(egui::Margin::same(t.space.s4 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.label(egui::RichText::new(egui_phosphor::regular::SHIELD_CHECK).size(t.typ.title.size).color(p.warning.color()));
                ui.add(egui::Label::new(egui::RichText::new(format!("{} {title}", card_name(&s.name))).strong()).wrap());
            });
            ui.add_space(t.space.s2);
            ui.add(egui::Label::new("It will be able to:").wrap());
            for w in wants {
                ui.add(egui::Label::new(format!("  •  {}", describe_permission(w))).wrap());
            }
            ui.add_space(t.space.s3);
            ui.horizontal(|ui| {
                if ui.add(crate::widgets::primary(ui, "Approve")).clicked() {
                    answer = Some(true);
                }
                if ui.button("Keep disabled").clicked() {
                    answer = Some(false);
                }
            });
        });
    ui.add_space(t.space.s3);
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
            let p = crate::theme::palette(ui);
            let c = match tone.as_str() {
                "good" | "ok" | "passed" => p.success.color(),
                "bad" | "error" | "failed" => p.danger.color(),
                "warn" | "warning" => p.warning.color(),
                _ => p.text_muted.color(),
            };
            let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, c);
            ui.colored_label(c, text);
        }
        UiNode::Stepper { id, label, value, min, max } => {
            ui.horizontal(|ui| {
                let mut v = *value;
                if ui.small_button(egui_phosphor::regular::MINUS).on_hover_text(format!("{label}: less")).clicked() {
                    v -= 1;
                }
                ui.add(egui::DragValue::new(&mut v).range(*min..=*max));
                if ui.small_button(egui_phosphor::regular::PLUS).on_hover_text(format!("{label}: more")).clicked() {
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
    #[test]
    fn card_name_is_one_short_plain_line() {
        assert_eq!(super::card_name("Counts"), "Counts");
        assert_eq!(super::card_name("a\nb\u{1b}[31m\u{202e}c"), "a b [31m c");
        let long = super::card_name(&"x".repeat(500));
        assert_eq!(long.chars().count(), 60);
        assert!(long.ends_with('…'));
    }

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

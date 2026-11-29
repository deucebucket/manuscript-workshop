//! Manuscript fonts in the native app: the font pack of each manuscript (see
//! `ws_api::fontpack`), loaded into egui as one font family per font, with the app's own fonts
//! as fallback so digits and punctuation the pack lacks still draw. TTF and OTF load as they are,
//! WOFF is unpacked; WOFF2 is listed but needs converting to TTF first (the browser UI reads all
//! four).
//!
//! Defence in depth, because a font is a third-party file:
//!
//! 1. Every font is checked before egui sees it, in a worker process (this program started as
//!    `ws-native --font-check-worker`, see [`ws_api::fontguard`]) with hard memory, CPU and
//!    wall-clock limits. The worker runs the budgeted checks of [`ws_api::fontcheck`] (every
//!    glyph drawn, measured and rasterised the way egui does) and then lays the font out in a
//!    headless egui at the sizes the app uses ([`egui_trial`]). If the worker survives, egui
//!    will too; if it dies, the font is refused. Checks run off the UI thread; adding a font
//!    shows its progress and can be cancelled.
//! 2. Text in a manuscript font is never drawn larger than the size at which its largest glyph is
//!    [`fontcheck::MAX_GLYPH_PX`] across ([`safe_points`]), and hinting (the font's own bytecode)
//!    is off, so the glyph boxes the worker measured are the ones egui rasterises.
//! 3. A font being installed is noted in the UI state folder (the guard file) until two frames
//!    after text was drawn in it, and a panic inside egui's text code notes every manuscript font
//!    of the session. A font noted when the app stopped is set aside at the next start, with a
//!    message; File › Manage fonts… lists it with a Remove button (no text is drawn in the
//!    manuscript font there), as does `ws font remove`.
//! 4. Verdicts are cached by the font's SHA-256, so each font is checked once.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ws_api::fontcheck::{self, Budget, Checked};
use ws_api::fontguard::{FontChecker, WorkerCmd, WorkerLimits};
use ws_api::fontpack::{self, FontEntry};
use ws_core::Author;
use ws_store::Store;

/// The argument that starts this program as a font-check worker.
pub const WORKER_ARG: &str = "--font-check-worker";
/// The native worker's limits: the egui trial needs room for a full glyph atlas (8192 × 8192).
pub const NATIVE_LIMITS: WorkerLimits = WorkerLimits { memory_bytes: 1 << 30, cpu_secs: 10, wall: Duration::from_secs(12), budget: Duration::from_secs(6) };

/// A font's state in egui.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// Registered; usable from the next frame on.
    Family(String),
    Failed(String),
}

/// A font check running off the UI thread: its answer (the TTF/OTF bytes and the largest glyph
/// box in em, or why not) and when it began.
type Check = (Receiver<Result<(Vec<u8>, f32), String>>, Instant);

/// How long the UI waits for a font check before the font is given up on (the worker's own wall
/// clock limit is shorter).
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// The guard file in the UI state folder (see the module docs).
const GUARD_FILE: &str = "font-installing";
const SKIP_FILE: &str = "fonts-skipped";

/// A font being installed whose text has not been seen on screen for two frames yet.
struct Installing {
    key: (String, String),
    /// The pass in which text in the font was first handed out for drawing.
    first_drawn: Option<u64>,
}

/// A font being added from a file (checked in a worker, then stored), off the UI thread.
pub struct Adding {
    pub name: String,
    pub started: Instant,
    rx: Receiver<Result<(String, String), String>>,
    cancel: Arc<AtomicBool>,
}

pub struct FontPacks {
    store: Store,
    library_dir: PathBuf,
    author: Author,
    checker: Arc<FontChecker>,
    /// The fonts of the manuscript last asked for.
    list: Option<(String, Result<Vec<FontEntry>, String>)>,
    loaded: HashMap<(String, String), Loaded>,
    /// The largest glyph box (em) of each installed family, for [`safe_points`].
    spans: HashMap<String, f32>,
    /// The font chosen per manuscript (variant), when not the default.
    pub choice: HashMap<String, String>,
    picking: Option<(String, Receiver<Option<PathBuf>>)>,
    adding: Option<Adding>,
    /// Fonts being read and checked off the UI thread.
    checking: HashMap<(String, String), Check>,
    installing: Option<Installing>,
    /// Font hashes set aside because the app stopped while they were in use.
    skipped: HashSet<String>,
    /// Where the guard and skip files live (the UI state folder); none: no guard.
    guard_dir: Option<PathBuf>,
    /// The last add's or remove's outcome, for the panel.
    pub message: Option<Result<String, String>>,
    /// Shown once at start when a font was set aside.
    pub notice: Option<String>,
    /// The Manage fonts window.
    pub manager_open: bool,
}

/// Every manuscript font installed in this session, for the panic hook (see the module docs).
static SESSION: Mutex<(Option<PathBuf>, Vec<String>)> = Mutex::new((None, Vec::new()));

fn install_panic_quarantine(guard_dir: Option<PathBuf>) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if let Ok(mut s) = SESSION.lock() {
        s.0 = guard_dir;
    }
    ONCE.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let in_text = info.location().is_some_and(|l| {
                let f = l.file().replace('\\', "/");
                f.contains("epaint") && (f.contains("/text/") || f.contains("texture_atlas"))
            });
            if in_text {
                if let Ok(s) = SESSION.try_lock() {
                    if let (Some(dir), false) = (&s.0, s.1.is_empty()) {
                        let _ = std::fs::write(dir.join(GUARD_FILE), s.1.join("\n"));
                    }
                }
            }
            prev(info)
        }));
    });
}

impl FontPacks {
    pub fn new(store: Store, library_dir: PathBuf, author: Author, guard_dir: Option<PathBuf>) -> FontPacks {
        let (skipped, fresh) = guard_dir.as_deref().map(take_guard).unwrap_or_default();
        let mut checker = FontChecker::new(WorkerCmd::this_program(&[WORKER_ARG]), "native", NATIVE_LIMITS);
        if let Some(d) = &guard_dir {
            checker = checker.with_cache_dir(d.join("font-verdicts"));
        }
        install_panic_quarantine(guard_dir.clone());
        let notice = (!fresh.is_empty()).then(|| {
            format!(
                "{} stopped the app the last time it was loaded, so it is set aside. File › Manage fonts… lists it with a Remove button (or use `ws font remove`).",
                if fresh.len() == 1 { "A manuscript font".to_string() } else { format!("{} manuscript fonts", fresh.len()) }
            )
        });
        FontPacks {
            store,
            library_dir,
            author,
            checker: Arc::new(checker),
            list: None,
            loaded: HashMap::new(),
            spans: HashMap::new(),
            choice: HashMap::new(),
            picking: None,
            adding: None,
            checking: HashMap::new(),
            installing: None,
            skipped,
            guard_dir,
            message: None,
            manager_open: notice.is_some(),
            notice,
        }
    }

    /// The fonts of `m` (read once; [`FontPacks::refresh`] reads again).
    pub fn fonts(&mut self, m: &str) -> &[FontEntry] {
        if self.list.as_ref().is_none_or(|(x, _)| x != m) {
            self.list = Some((m.to_string(), fontpack::list(&self.store, m)));
        }
        match &self.list {
            Some((_, Ok(v))) => v,
            _ => &[],
        }
    }

    pub fn refresh(&mut self) {
        self.list = None;
    }

    /// The scribe fonts (alphabet fonts, variants `alpha_*`, belong to their alphabet layer).
    pub fn text_fonts(&mut self, m: &str) -> Vec<FontEntry> {
        self.fonts(m).iter().filter(|f| !f.variant.starts_with(crate::textpane::ALPHA_PREFIX)).cloned().collect()
    }

    /// The font to draw text of `m` with: the chosen one, else the default, else the first.
    pub fn current(&mut self, m: &str) -> Option<FontEntry> {
        let fonts = self.text_fonts(m);
        let chosen = self.choice.get(m).cloned();
        fonts.iter().find(|f| Some(&f.variant) == chosen.as_ref()).or_else(|| fonts.iter().find(|f| f.variant == "default")).or(fonts.first()).cloned()
    }

    /// The font of an alphabet layer (`alpha_<id>` has the variant of the same name).
    pub fn alphabet_font(&mut self, m: &str, layer: &str) -> Option<FontEntry> {
        self.fonts(m).iter().find(|f| f.variant == layer).cloned()
    }

    /// The egui family of a font, registering it on first use (the check runs off the UI thread,
    /// so this is `None` for a frame or two). `None` until it is usable, and for good when it
    /// failed. Callers draw text in the family as soon as it is returned: the guard stays set
    /// until two frames after that.
    pub fn family(&mut self, ctx: &egui::Context, m: &str, f: &FontEntry) -> Option<egui::FontFamily> {
        let key = (m.to_string(), f.variant.clone());
        if !self.loaded.contains_key(&key) {
            self.start_or_finish(ctx, &key, f);
        }
        match self.loaded.get(&key) {
            Some(Loaded::Family(name)) => {
                let fam = egui::FontFamily::Name(name.as_str().into());
                // fonts set this frame are in use from the next one
                let ready = ctx.fonts(|x| x.definitions().families.contains_key(&fam));
                if ready {
                    self.drawn(ctx, &key);
                }
                ready.then_some(fam)
            }
            _ => None,
        }
    }

    /// Text in the font being installed is drawn this pass: clear the guard two passes later,
    /// when that frame has been laid out, rasterised and shown.
    fn drawn(&mut self, ctx: &egui::Context, key: &(String, String)) {
        let Some(i) = self.installing.as_mut().filter(|i| i.key == *key) else { return };
        let pass = ctx.cumulative_pass_nr();
        match i.first_drawn {
            None => i.first_drawn = Some(pass),
            Some(p) if pass >= p + 2 => {
                self.installing = None;
                self.clear_guard();
                return;
            }
            Some(_) => {}
        }
        ctx.request_repaint();
    }

    /// The text size to draw `family` at: `want`, or less when its largest glyph would be more
    /// than [`fontcheck::MAX_GLYPH_PX`] across (the app's own fonts are never limited).
    pub fn clamp_size(&self, family: &egui::FontFamily, want: f32, pixels_per_point: f32) -> f32 {
        match family {
            egui::FontFamily::Name(n) => self.spans.get(n.as_ref()).map_or(want, |&s| safe_points(s, pixels_per_point, want)),
            _ => want,
        }
    }

    fn fail(&mut self, key: (String, String), name: &str, e: String) {
        crate::applog::warn(format!("font {name} of {}: {e}", key.0));
        self.loaded.insert(key, Loaded::Failed(e));
    }

    /// Start the check of a font, or take its result and install it.
    fn start_or_finish(&mut self, ctx: &egui::Context, key: &(String, String), f: &FontEntry) {
        if self.skipped.contains(&f.sha256) && !f.sha256.is_empty() {
            return self.fail(key.clone(), &f.name(), "this font stopped the app the last time it was loaded, so it is set aside; remove it or add a repaired copy".into());
        }
        if self.installing.is_some() {
            // one font at a time, so the guard always names the one that was being installed
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if let Some((rx, started)) = self.checking.get(key) {
            match rx.try_recv() {
                Ok(Ok((sfnt, span))) => {
                    self.checking.remove(key);
                    let name = format!("ms-font:{}:{}:{}", key.0, f.variant, &f.sha256.get(..12).unwrap_or(""));
                    self.set_guard(&f.sha256);
                    if let Ok(mut s) = SESSION.lock() {
                        s.1.push(f.sha256.clone());
                    }
                    self.installing = Some(Installing { key: key.clone(), first_drawn: None });
                    self.spans.insert(name.clone(), span);
                    install(ctx, &name, sfnt);
                    self.loaded.insert(key.clone(), Loaded::Family(name));
                    ctx.request_repaint();
                }
                Ok(Err(e)) => {
                    self.checking.remove(key);
                    self.fail(key.clone(), &f.name(), e);
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.checking.remove(key);
                    self.fail(key.clone(), &f.name(), "the font check stopped unexpectedly".into());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) if started.elapsed() > CHECK_TIMEOUT => {
                    self.checking.remove(key);
                    self.fail(key.clone(), &f.name(), format!("checking the font took longer than {} s; it is skipped", CHECK_TIMEOUT.as_secs()));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            }
            return;
        }
        let (tx, rx) = channel();
        let path = f.path(&self.library_dir, &key.0);
        let checker = self.checker.clone();
        std::thread::spawn(move || {
            let _ = tx.send(load_checked(&path, &checker));
        });
        self.checking.insert(key.clone(), (rx, Instant::now()));
        ctx.request_repaint_after(Duration::from_millis(20));
    }

    /// Why a font did not load, if it did not.
    pub fn problem(&self, m: &str, f: &FontEntry) -> Option<String> {
        match self.loaded.get(&(m.to_string(), f.variant.clone())) {
            Some(Loaded::Failed(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// A font's state in words, for the Manage fonts window.
    pub fn status(&self, m: &str, f: &FontEntry) -> (bool, String) {
        let key = (m.to_string(), f.variant.clone());
        if !f.sha256.is_empty() && self.skipped.contains(&f.sha256) {
            return (false, "Set aside: it stopped the app the last time it was loaded".into());
        }
        match self.loaded.get(&key) {
            Some(Loaded::Failed(e)) => (false, format!("Not loaded: {e}")),
            Some(Loaded::Family(_)) => (true, "Loaded".into()),
            None if self.checking.contains_key(&key) => (true, "Checking…".into()),
            None => (true, "Not loaded yet (loads when its text is shown)".into()),
        }
    }

    fn set_guard(&self, sha: &str) {
        if let Some(d) = &self.guard_dir {
            let _ = std::fs::create_dir_all(d);
            let _ = std::fs::write(d.join(GUARD_FILE), sha);
        }
    }

    fn clear_guard(&self) {
        if let Some(d) = &self.guard_dir {
            let _ = std::fs::remove_file(d.join(GUARD_FILE));
        }
    }

    /// Ask for a font file for `m` (a file dialog off the UI thread).
    pub fn pick(&mut self, m: &str) {
        if self.picking.is_some() || self.adding.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let p = rfd::FileDialog::new().set_title("Choose a font for this manuscript (TTF, OTF, WOFF or WOFF2)").add_filter("Fonts", &["ttf", "otf", "woff", "woff2"]).pick_file();
            let _ = tx.send(p);
        });
        self.picking = Some((m.to_string(), rx));
    }

    /// The font being added, if any (for a progress line with a Cancel button).
    pub fn adding(&self) -> Option<&Adding> {
        self.adding.as_ref()
    }

    /// Cancel the font being added (its worker is killed at once).
    pub fn cancel_add(&mut self) {
        if let Some(a) = &self.adding {
            a.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Take a picked file and start adding it; take a finished add. Returns true while something
    /// changed or is in progress (the caller repaints).
    pub fn poll(&mut self) -> bool {
        if let Some(a) = &self.adding {
            return match a.rx.try_recv() {
                Ok(r) => {
                    self.adding = None;
                    self.finish_add(r);
                    true
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.adding = None;
                    self.message = Some(Err("adding the font stopped unexpectedly".into()));
                    true
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => true,
            };
        }
        let Some((m, rx)) = &self.picking else { return false };
        let Ok(path) = rx.try_recv() else { return false };
        let m = m.clone();
        self.picking = None;
        match path {
            Some(p) => {
                match self.start_add(&m, &p) {
                    Ok(()) => {}
                    Err(e) => self.message = Some(Err(e)),
                }
                true
            }
            None => false,
        }
    }

    fn finish_add(&mut self, r: Result<(String, String), String>) {
        match r {
            Ok((m, variant)) => {
                self.refresh();
                self.loaded.retain(|k, _| !(k.0 == m && k.1 == variant));
                let name = self.fonts(&m).iter().find(|f| f.variant == variant).map(|f| f.name()).unwrap_or_else(|| variant.clone());
                crate::applog::info(format!("font {name} added to {m} as {variant}"));
                self.message = Some(Ok(format!("Added {name} ({})", if variant == "default" { "the default font".to_string() } else { format!("variant {variant}") })));
            }
            Err(e) => self.message = Some(Err(e)),
        }
    }

    /// What adding `path` to `m` needs: the bytes and the variant (the default when `m` has none,
    /// else one named after the file).
    fn prepare_add(&mut self, m: &str, path: &Path) -> Result<(Vec<u8>, String, String), String> {
        let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
        if len > fontpack::MAX_FONT_BYTES as u64 {
            return Err(format!("a font is at most {} MB", fontpack::MAX_FONT_BYTES >> 20));
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if fontcheck::Kind::sniff(&bytes) == Some(fontcheck::Kind::Woff2) {
            return Err("WOFF2 fonts show only in the browser UI; for this app, add the font as TTF, OTF or WOFF".into());
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("font").to_string();
        let has_default = self.fonts(m).iter().any(|f| f.variant == "default");
        let variant = if has_default { variant_name(&stem) } else { "default".into() };
        Ok((bytes, variant, stem))
    }

    /// Add the font at `path` to `m` off the UI thread (see [`FontPacks::adding`]).
    pub fn start_add(&mut self, m: &str, path: &Path) -> Result<(), String> {
        let (bytes, variant, stem) = self.prepare_add(m, path)?;
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (store, lib, author, checker, m2, k) = (self.store.clone(), self.library_dir.clone(), self.author.clone(), self.checker.clone(), m.to_string(), cancel.clone());
        std::thread::spawn(move || {
            let r = fontpack::save(&store, &lib, &m2, &variant, Some(&stem), &bytes, &author, &checker, &k).map(|e| (m2, e.variant));
            let _ = tx.send(r);
        });
        self.adding = Some(Adding { name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), started: Instant::now(), rx, cancel });
        Ok(())
    }

    /// Add the font at `path` to `m` and wait (scripts). The check is the same worker, bounded
    /// by its limits.
    pub fn add_file(&mut self, m: &str, path: &Path) -> Result<String, String> {
        let (bytes, variant, stem) = self.prepare_add(m, path)?;
        let r = fontpack::save(&self.store, &self.library_dir, m, &variant, Some(&stem), &bytes, &self.author, &self.checker, &AtomicBool::new(false)).map(|e| (m.to_string(), e.variant));
        let ok = r.is_ok();
        self.finish_add(r);
        match self.message.clone() {
            Some(Ok(msg)) if ok => Ok(msg),
            Some(Err(e)) => Err(e),
            _ => Err("the font was not added".into()),
        }
    }

    /// Remove a font of `m` (its record, and its file when no other font of `m` uses it).
    pub fn remove(&mut self, m: &str, variant: &str) -> Result<String, String> {
        let name = self.fonts(m).iter().find(|f| f.variant == variant).map(|f| f.name()).unwrap_or_else(|| variant.to_string());
        if !fontpack::remove(&self.store, &self.library_dir, m, variant, &self.author)? {
            return Err(format!("{m} has no font {variant}"));
        }
        self.refresh();
        self.loaded.retain(|k, _| !(k.0 == m && k.1 == variant));
        if self.choice.get(m).is_some_and(|v| v == variant) {
            self.choice.remove(m);
        }
        crate::applog::info(format!("font {name} ({variant}) removed from {m}"));
        Ok(format!("Removed {name}"))
    }

    /// Let a set-aside font load again (it is guarded as on first load: if it stops the app
    /// again, it is set aside again).
    pub fn allow_again(&mut self, m: &str, f: &FontEntry) {
        self.skipped.remove(&f.sha256);
        if let Some(d) = &self.guard_dir {
            write_skips(d, &self.skipped);
        }
        self.loaded.remove(&(m.to_string(), f.variant.clone()));
    }

    /// The Manage fonts window and the start-up notice. Nothing here is drawn in a manuscript
    /// font, so it works when the text pane cannot.
    pub fn windows(&mut self, ctx: &egui::Context, m: Option<&str>) {
        if !self.manager_open {
            return;
        }
        let mut open = true;
        let mut act: Option<(String, FontEntry, bool)> = None;
        let mut add = false;
        egui::Window::new("Manuscript fonts").id(egui::Id::new("font-manager")).open(&mut open).collapsible(false).resizable(true).default_width(460.0).show(ctx, |ui| {
            if let Some(n) = &self.notice {
                ui.colored_label(ui.visuals().warn_fg_color, n);
                ui.separator();
            }
            let Some(m) = m else {
                ui.label("Open a manuscript to see its fonts.");
                return;
            };
            let fonts = self.fonts(m).to_vec();
            if fonts.is_empty() {
                ui.label("This manuscript has no fonts.");
            }
            egui::Grid::new("font-manager-grid").num_columns(3).striped(true).spacing([12.0, 6.0]).show(ui, |ui| {
                for f in &fonts {
                    let (fine, status) = self.status(m, f);
                    ui.label(format!("{}  ({})", f.name(), f.variant));
                    let s = egui::RichText::new(status);
                    ui.label(if fine { s } else { s.color(ui.visuals().warn_fg_color) });
                    ui.horizontal(|ui| {
                        if ui.button("Remove").on_hover_text("Remove this font from the manuscript").clicked() {
                            act = Some((m.to_string(), f.clone(), true));
                        }
                        if self.skipped.contains(&f.sha256) && ui.button("Allow again").on_hover_text("Load it again (if it stops the app again, it is set aside again)").clicked() {
                            act = Some((m.to_string(), f.clone(), false));
                        }
                    });
                    ui.end_row();
                }
            });
            ui.separator();
            match &self.adding {
                Some(a) => {
                    let mut cancel = false;
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(format!("Checking {}… {} s", a.name, a.started.elapsed().as_secs()));
                        cancel = ui.button("Cancel").clicked();
                    });
                    if cancel {
                        self.cancel_add();
                    }
                }
                None => add = ui.button("Add a font…").clicked(),
            }
            if let Some(Ok(msg)) | Some(Err(msg)) = &self.message {
                ui.label(msg);
            }
        });
        if let Some((m, f, remove)) = act {
            if remove {
                self.message = Some(self.remove(&m, &f.variant));
            } else {
                self.allow_again(&m, &f);
            }
        }
        if add {
            if let Some(m) = m {
                self.pick(m);
            }
        }
        if !open {
            self.manager_open = false;
            self.notice = None;
        }
    }
}

impl Drop for FontPacks {
    /// A clean exit while a font's guard is still set means the font did not stop the app. During
    /// a panic the guard stays, so that font is set aside at the next start.
    fn drop(&mut self) {
        if self.installing.is_some() && !std::thread::panicking() {
            self.clear_guard();
        }
    }
}

/// The text size (points) at which a font whose largest glyph box is `span_em` em draws that
/// glyph at most [`fontcheck::MAX_GLYPH_PX`] pixels across; `want` when that is smaller.
pub fn safe_points(span_em: f32, pixels_per_point: f32, want: f32) -> f32 {
    let cap = fontcheck::MAX_GLYPH_PX / (span_em.max(1.0) * pixels_per_point.max(0.25));
    want.min(cap).max(1.0)
}

/// Read a stored font and check it in a worker; the plain TTF/OTF bytes for egui and the largest
/// glyph box, or why not.
fn load_checked(path: &Path, checker: &FontChecker) -> Result<(Vec<u8>, f32), String> {
    let len = std::fs::metadata(path).map_err(|e| format!("cannot read the font file: {e}"))?.len();
    if len > fontcheck::MAX_SFNT_BYTES as u64 {
        return Err("the font file is too large".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read the font file: {e}"))?;
    let c = checker.check(&bytes, &AtomicBool::new(false))?;
    match (c.kind, c.sfnt) {
        (fontcheck::Kind::Woff2, _) | (_, None) => Err("WOFF2 fonts show in the browser UI; for this app, add the font as TTF, OTF or WOFF".into()),
        (_, Some(s)) => Ok((s, c.glyph_span_em)),
    }
}

/// Inside the worker, after the checks passed: install the font in a headless egui exactly as
/// the app does and lay out the mapped characters at a small, the largest pane and the largest
/// allowed size (the glyphs are rasterised into egui's atlas as they are laid out). If this
/// process survives within its limits, the app's egui will too.
pub fn egui_trial(c: &Checked, budget: Budget) -> Result<(), String> {
    let sfnt = c.sfnt.clone().ok_or("no font data")?;
    let ctx = egui::Context::default();
    let input = || egui::RawInput { max_texture_side: Some(8192), ..Default::default() };
    let _ = ctx.run_ui(input(), |_| {});
    let fam = install(&ctx, "trial", sfnt);
    let _ = ctx.run_ui(input(), |_| {});
    let largest = safe_points(c.glyph_span_em, 1.0, f32::MAX);
    let text: Vec<char> = c.sample.iter().copied().filter(|ch| !ch.is_control()).collect();
    for (size, limit) in [(12.0, text.len()), (48.0, text.len()), (largest, 256)] {
        for run in text[..limit.min(text.len())].chunks(24) {
            budget.check()?;
            let s: String = run.iter().collect();
            ctx.fonts_mut(|f| {
                let _ = f.layout_no_wrap(s, egui::FontId::new(size, fam.clone()), egui::Color32::WHITE);
            });
        }
    }
    Ok(())
}

fn write_skips(dir: &Path, skipped: &HashSet<String>) {
    let mut all: Vec<&String> = skipped.iter().collect();
    all.sort();
    let _ = std::fs::write(dir.join(SKIP_FILE), all.iter().map(|s| format!("{s}\n")).collect::<String>());
}

/// At start: the fonts a stopped run was installing (or had in use when egui's text code
/// panicked) go on the skip list (kept in `dir`). Returns (all skipped, newly skipped).
fn take_guard(dir: &Path) -> (HashSet<String>, Vec<String>) {
    let mut skipped: HashSet<String> = std::fs::read_to_string(dir.join(SKIP_FILE)).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    let mut fresh = Vec::new();
    if let Ok(text) = std::fs::read_to_string(dir.join(GUARD_FILE)) {
        for sha in text.lines().map(str::trim).filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_hexdigit())) {
            if skipped.insert(sha.to_string()) {
                crate::applog::warn(format!("a font ({}) was in use when the app last stopped; it is set aside from now on", &sha[..sha.len().min(12)]));
                fresh.push(sha.to_string());
            }
        }
        write_skips(dir, &skipped);
        let _ = std::fs::remove_file(dir.join(GUARD_FILE));
    }
    (skipped, fresh)
}

/// Add a font (TTF/OTF bytes) to egui as the family `name`, with the app's fonts as fallback.
/// Text in it is shaped by egui (harfrust): the font's ligatures and contextual forms (`liga`,
/// `rlig`, `calt`, kerning) apply, as in the browser. Hinting is off (no font bytecode runs).
/// Usable from the next pass.
pub fn install(ctx: &egui::Context, name: &str, sfnt: Vec<u8>) -> egui::FontFamily {
    let mut defs = ctx.fonts(|x| x.definitions().clone());
    let mut data = egui::FontData::from_owned(sfnt);
    data.tweak.hinting = Some(false);
    defs.font_data.insert(name.to_string(), std::sync::Arc::new(data));
    let mut chain = vec![name.to_string()];
    chain.extend(defs.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default());
    let fam = egui::FontFamily::Name(name.into());
    defs.families.insert(fam.clone(), chain);
    ctx.set_fonts(defs);
    fam
}

/// A variant name from a file name: letters, digits, `_` and `-`, at most 40.
pub fn variant_name(stem: &str) -> String {
    let s: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() || s == "default" { "font".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_that_was_installing_at_a_crash_is_skipped_next_time() {
        let dir = tempfile::tempdir().unwrap();
        assert!(take_guard(dir.path()).0.is_empty());
        std::fs::write(dir.path().join(GUARD_FILE), "abc123").unwrap();
        let (s, fresh) = take_guard(dir.path());
        assert!(s.contains("abc123"));
        assert_eq!(fresh, ["abc123"]);
        assert!(!dir.path().join(GUARD_FILE).exists());
        // remembered across starts, and not announced again
        let (s, fresh) = take_guard(dir.path());
        assert!(s.contains("abc123") && fresh.is_empty());
        // the panic hook writes every font of the session, one per line
        std::fs::write(dir.path().join(GUARD_FILE), "def456\n0a0b\nnot hex!\n").unwrap();
        let (s, fresh) = take_guard(dir.path());
        assert_eq!(fresh, ["def456", "0a0b"]);
        assert!(!s.contains("not hex!"));
    }

    #[test]
    fn text_sizes_keep_the_largest_glyph_within_the_atlas_limit() {
        // an ordinary font (largest glyph 1.3 em) at the pane's sizes is not limited
        assert_eq!(safe_points(1.3, 1.0, 48.0), 48.0);
        assert_eq!(safe_points(1.3, 2.0, 160.0), 160.0f32.min(1024.0 / 2.6));
        // a long Arabic glyph of 12 em at the overlay's 160 points on a 2x screen
        let p = safe_points(12.0, 2.0, 160.0);
        assert!(p * 2.0 * 12.0 <= fontcheck::MAX_GLYPH_PX + 0.01, "{p}");
        // the worst a passed font can be: 32 em across, zoomed 5x on a 3x screen
        let p = safe_points(2.0 * fontcheck::MAX_EXTENT_EM, 15.0, 160.0);
        assert!(p * 15.0 * 2.0 * fontcheck::MAX_EXTENT_EM <= fontcheck::MAX_GLYPH_PX + 0.01 || p == 1.0, "{p}");
    }

    /// The fixture font (generated, see `tests/fixtures/make_liga_font.py`) has `c`, `h` (300 units
    /// each) and a `liga` rule c h -> c_h (900 units).
    const LIGA_FONT: &[u8] = include_bytes!("../tests/fixtures/liga-test.ttf");

    #[test]
    fn manuscript_fonts_are_shaped_with_their_ligatures() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let fam = install(&ctx, "liga-test", LIGA_FONT.to_vec());
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        let width = |text: &str| ctx.fonts_mut(|f| f.layout_no_wrap(text.into(), egui::FontId::new(100.0, fam.clone()), egui::Color32::WHITE)).size().x;
        let (ch, c, h) = (width("ch"), width("c"), width("h"));
        assert!((c - 30.0).abs() < 1.0 && (h - 30.0).abs() < 1.0, "c {c} h {h}");
        assert!((ch - 90.0).abs() < 1.0, "\"ch\" is the 900-unit ligature, not c + h (60): {ch}");
        assert!((width("c h") - (30.0 + 25.0 + 30.0)).abs() < 1.0, "a space breaks the ligature");
        // egui keeps one entry per character for cursors; the ligature's ink is all on the first
        let g = ctx.fonts_mut(|f| f.layout_no_wrap("ch".into(), egui::FontId::new(100.0, fam.clone()), egui::Color32::WHITE));
        let widths: Vec<f32> = g.rows[0].glyphs.iter().map(|x| x.advance_width).collect();
        assert!((widths[0] - 90.0).abs() < 1.0 && widths.iter().skip(1).all(|w| w.abs() < 1.0), "{widths:?}");
    }

    #[test]
    fn the_egui_trial_passes_an_ordinary_font() {
        let c = fontcheck::check_here(LIGA_FONT, Budget::new(Duration::from_secs(10))).unwrap();
        egui_trial(&c, Budget::new(Duration::from_secs(10))).unwrap();
    }

    /// The trial runs egui's real code: a glyph too large for the atlas (here a 30 em glyph whose
    /// size the checks are told is 1 em) panics inside egui, which in the worker means the font
    /// is refused instead of the app crashing.
    #[test]
    fn the_egui_trial_reaches_the_atlas_limits_the_app_would_hit() {
        let wide = include_bytes!("../../ws-api/tests/fixtures/hostile-fonts/wide_glyph.ttf");
        let c = Checked { kind: fontcheck::Kind::Ttf, sfnt: Some(wide.to_vec()), glyphs: 29, mapped_chars: 27, glyph_span_em: 1.0, sample: vec!['a', 'b'] };
        let r = std::panic::catch_unwind(|| egui_trial(&c, Budget::new(Duration::from_secs(10))));
        assert!(r.is_err(), "egui should refuse a 30 em glyph at 1024 px");
    }

    #[test]
    fn variant_names_are_plain() {
        assert_eq!(variant_name("My Font (v2)"), "My-Font--v2");
        assert_eq!(variant_name("???"), "font");
        assert_eq!(variant_name("default"), "font");
        assert_eq!(variant_name(&"x".repeat(80)).len(), 40);
    }
}

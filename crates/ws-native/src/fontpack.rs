//! Manuscript fonts in the native app: the font pack of each manuscript (see
//! `ws_api::fontpack`), loaded into egui as one font family per font, with the app's own fonts
//! as fallback so digits and punctuation the pack lacks still draw. TTF and OTF load as they are,
//! WOFF is unpacked; WOFF2 is listed but needs converting to TTF first (the browser UI reads all
//! four).
//!
//! Every font is checked before egui sees it ([`ws_api::fontcheck`]: bounded sizes, a sane table
//! directory, a parse in egui's own font parser), off the UI thread and with a time limit. A font
//! that fails is skipped with the reason shown in the pane; the app keeps running. As a last line
//! of defence, a font that is being installed is noted in the UI state folder until the frame after
//! it loaded: if the app died in between, that font is skipped at the next start.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use ws_api::fontcheck;
use ws_api::fontpack::{self, FontEntry};
use ws_core::Author;
use ws_store::Store;

/// A font's state in egui.
#[derive(Debug, Clone, PartialEq)]
pub enum Loaded {
    /// Registered; usable from the next frame on.
    Family(String),
    Failed(String),
}

/// A font check running off the UI thread: its answer (the TTF/OTF bytes, or why not) and when it began.
type Check = (Receiver<Result<Vec<u8>, String>>, Instant);

/// How long a font check may take before the font is given up on.
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// The guard file in the UI state folder (see the module docs).
const GUARD_FILE: &str = "font-installing";
const SKIP_FILE: &str = "fonts-skipped";

pub struct FontPacks {
    store: Store,
    library_dir: PathBuf,
    author: Author,
    /// The fonts of the manuscript last asked for.
    list: Option<(String, Result<Vec<FontEntry>, String>)>,
    loaded: HashMap<(String, String), Loaded>,
    /// The font chosen per manuscript (variant), when not the default.
    pub choice: HashMap<String, String>,
    picking: Option<(String, Receiver<Option<PathBuf>>)>,
    /// Fonts being read and checked off the UI thread.
    checking: HashMap<(String, String), Check>,
    /// Fonts installed whose first successful frame has not been seen yet: (key, guard id).
    installing: Option<((String, String), String)>,
    /// Font hashes skipped because the app died while installing them.
    skipped: HashSet<String>,
    /// Where the guard and skip files live (the UI state folder); none: no guard.
    guard_dir: Option<PathBuf>,
    /// The last add's outcome, for the panel.
    pub message: Option<Result<String, String>>,
}

impl FontPacks {
    pub fn new(store: Store, library_dir: PathBuf, author: Author, guard_dir: Option<PathBuf>) -> FontPacks {
        let skipped = guard_dir.as_deref().map(take_guard).unwrap_or_default();
        FontPacks {
            store,
            library_dir,
            author,
            list: None,
            loaded: HashMap::new(),
            choice: HashMap::new(),
            picking: None,
            checking: HashMap::new(),
            installing: None,
            skipped,
            guard_dir,
            message: None,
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
    /// so this is `None` for a frame or two). `None` until it is usable, and for good when it failed.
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
                if ready && self.installing.as_ref().is_some_and(|(k, _)| *k == key) {
                    // egui built its fonts with this one and drew a frame: it is safe
                    self.installing = None;
                    self.clear_guard();
                }
                ready.then_some(fam)
            }
            _ => None,
        }
    }

    fn fail(&mut self, key: (String, String), name: &str, e: String) {
        crate::applog::warn(format!("font {name} of {}: {e}", key.0));
        self.loaded.insert(key, Loaded::Failed(e));
    }

    /// Start the check of a font, or take its result and install it.
    fn start_or_finish(&mut self, ctx: &egui::Context, key: &(String, String), f: &FontEntry) {
        if self.skipped.contains(&f.sha256) && !f.sha256.is_empty() {
            return self.fail(key.clone(), &f.name(), "this font stopped the app the last time it was loaded, so it is skipped; remove it or add a repaired copy".into());
        }
        if self.installing.is_some() {
            // one font at a time, so the guard always names the one that was being installed
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        if let Some((rx, started)) = self.checking.get(key) {
            match rx.try_recv() {
                Ok(Ok(sfnt)) => {
                    self.checking.remove(key);
                    let name = format!("ms-font:{}:{}:{}", key.0, f.variant, &f.sha256.get(..12).unwrap_or(""));
                    self.set_guard(&f.sha256);
                    self.installing = Some((key.clone(), f.sha256.clone()));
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
        std::thread::spawn(move || {
            let _ = tx.send(load_checked(&path));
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
        if self.picking.is_some() {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let p = rfd::FileDialog::new().set_title("Choose a font for this manuscript (TTF, OTF, WOFF or WOFF2)").add_filter("Fonts", &["ttf", "otf", "woff", "woff2"]).pick_file();
            let _ = tx.send(p);
        });
        self.picking = Some((m.to_string(), rx));
    }

    /// Take a picked file and add it. Returns true when the fonts changed.
    pub fn poll(&mut self) -> bool {
        let Some((m, rx)) = &self.picking else { return false };
        let Ok(path) = rx.try_recv() else { return false };
        let m = m.clone();
        self.picking = None;
        match path {
            Some(p) => {
                let r = self.add_file(&m, &p);
                self.message = Some(r);
                true
            }
            None => false,
        }
    }

    /// Add the font at `path` to `m`: the default when it has none, else a variant named after the
    /// file.
    pub fn add_file(&mut self, m: &str, path: &std::path::Path) -> Result<String, String> {
        let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
        if len > fontpack::MAX_FONT_BYTES as u64 {
            return Err(format!("a font is at most {} MB", fontpack::MAX_FONT_BYTES >> 20));
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        // checked again (and refused) by `save`; checked here first for the native-only rules
        if let Ok(c) = fontcheck::check(&bytes) {
            if c.kind == fontcheck::Kind::Woff2 {
                return Err("WOFF2 fonts show only in the browser UI; for this app, add the font as TTF, OTF or WOFF".into());
            }
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("font");
        let has_default = self.fonts(m).iter().any(|f| f.variant == "default");
        let variant = if has_default { variant_name(stem) } else { "default".into() };
        let e = fontpack::save(&self.store, &self.library_dir, m, &variant, Some(stem), &bytes, &self.author)?;
        self.refresh();
        self.loaded.retain(|k, _| !(k.0 == m && k.1 == variant));
        crate::applog::info(format!("font {} added to {m} as {}", e.name(), e.variant));
        Ok(format!("Added {} ({})", e.name(), if e.variant == "default" { "the default font".to_string() } else { format!("variant {}", e.variant) }))
    }

    /// Remove a font of `m` (its record; see [`fontpack::remove`]).
    pub fn remove(&mut self, m: &str, variant: &str) -> Result<String, String> {
        let name = self.fonts(m).iter().find(|f| f.variant == variant).map(|f| f.name()).unwrap_or_else(|| variant.to_string());
        if !fontpack::remove(&self.store, m, variant, &self.author)? {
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
}

/// Read a stored font and check it; the plain TTF/OTF bytes for egui, or why not.
fn load_checked(path: &Path) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path).map_err(|e| format!("cannot read the font file: {e}"))?.len();
    if len > fontcheck::MAX_SFNT_BYTES as u64 {
        return Err("the font file is too large".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read the font file: {e}"))?;
    let c = fontcheck::check(&bytes)?;
    match (c.kind, c.sfnt) {
        (fontcheck::Kind::Woff2, _) | (_, None) => Err("WOFF2 fonts show in the browser UI; for this app, add the font as TTF, OTF or WOFF".into()),
        (_, Some(s)) => Ok(s),
    }
}

/// At start: the font a crashed run was installing goes on the skip list (kept in `dir`).
fn take_guard(dir: &Path) -> HashSet<String> {
    let skip_path = dir.join(SKIP_FILE);
    let mut skipped: HashSet<String> = std::fs::read_to_string(&skip_path).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
    if let Ok(sha) = std::fs::read_to_string(dir.join(GUARD_FILE)) {
        let sha = sha.trim().to_string();
        if !sha.is_empty() && sha.len() <= 64 && skipped.insert(sha.clone()) {
            crate::applog::warn(format!("a font ({}) was being loaded when the app last stopped; it is skipped from now on", &sha[..sha.len().min(12)]));
            let mut all: Vec<&String> = skipped.iter().collect();
            all.sort();
            let _ = std::fs::write(&skip_path, all.iter().map(|s| format!("{s}\n")).collect::<String>());
        }
        let _ = std::fs::remove_file(dir.join(GUARD_FILE));
    }
    skipped
}

/// Add a font (TTF/OTF bytes) to egui as the family `name`, with the app's fonts as fallback.
/// Text in it is shaped by egui (harfrust): the font's ligatures and contextual forms (`liga`,
/// `rlig`, `calt`, kerning) apply, as in the browser. Usable from the next pass.
pub fn install(ctx: &egui::Context, name: &str, sfnt: Vec<u8>) -> egui::FontFamily {
    let mut defs = ctx.fonts(|x| x.definitions().clone());
    defs.font_data.insert(name.to_string(), std::sync::Arc::new(egui::FontData::from_owned(sfnt)));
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
    fn stored_fonts_are_checked_before_egui_sees_them() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f.ttf");
        for bad in [&b"OTTO"[..], &[0, 1, 0, 0], &LIGA_FONT[..11], &LIGA_FONT[..LIGA_FONT.len() - 1]] {
            std::fs::write(&p, bad).unwrap();
            assert!(load_checked(&p).is_err(), "{} bytes", bad.len());
        }
        std::fs::write(&p, LIGA_FONT).unwrap();
        assert_eq!(load_checked(&p).unwrap(), LIGA_FONT);
        assert!(load_checked(&dir.path().join("missing.ttf")).is_err());
    }

    #[test]
    fn a_font_that_was_installing_at_a_crash_is_skipped_next_time() {
        let dir = tempfile::tempdir().unwrap();
        assert!(take_guard(dir.path()).is_empty());
        std::fs::write(dir.path().join(GUARD_FILE), "abc123").unwrap();
        let s = take_guard(dir.path());
        assert!(s.contains("abc123"));
        assert!(!dir.path().join(GUARD_FILE).exists());
        // remembered across starts
        assert!(take_guard(dir.path()).contains("abc123"));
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
    fn variant_names_are_plain() {
        assert_eq!(variant_name("My Font (v2)"), "My-Font--v2");
        assert_eq!(variant_name("???"), "font");
        assert_eq!(variant_name("default"), "font");
        assert_eq!(variant_name(&"x".repeat(80)).len(), 40);
    }
}

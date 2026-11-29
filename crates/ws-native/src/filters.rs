//! Image filters in the viewer: the page shown through one filter layer, or two layers side by
//! side with a split divider. The layers are the same renderings the server serves at
//! `/iiif-layers/...`, read from the shared layers cache. With the built-in filter set the app
//! renders a missing one itself, in-process and off the UI thread (into the same cache, so the
//! server then has it too); with an external renderer it shows what the server rendered.
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use ws_api::image_layers::{builtin_key, cached, enforce_cache_limit, render_builtin, touch_rendering, LayerMeta, Rendering};
use ws_core::Page;

/// The page image itself, listed first.
pub const ORIGINAL: &str = "original";

/// Which renderer the config uses (from `Config::layers_effective`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The built-in set: the app renders what is missing.
    Builtin,
    /// An external renderer: only what the server rendered is shown.
    External,
    /// Image layers are turned off.
    Off,
}

#[derive(Debug, Clone)]
pub struct Setup {
    pub mode: Mode,
    pub cache_root: PathBuf,
    pub library_dir: PathBuf,
    /// The layers cache size limit (`[layers] max_cache_mb`), applied after each render.
    pub max_cache: Option<u64>,
}

impl Setup {
    pub fn from_config(cfg: &ws_api::Config) -> Setup {
        let mode = match cfg.layers_effective() {
            None => Mode::Off,
            Some(l) if l.is_builtin() => Mode::Builtin,
            Some(_) => Mode::External,
        };
        let max_cache = cfg.layers_effective().and_then(|l| l.max_cache_bytes());
        Setup { mode, cache_root: cfg.layers_cache_dir(), library_dir: cfg.library_dir.clone(), max_cache }
    }
}

/// One choice of the filter picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub group: String,
}

type Job = ((String, String), Receiver<Result<Rendering, String>>);

pub struct Filters {
    pub setup: Setup,
    /// Shown layer (side A in compare); [`ORIGINAL`] is the page image.
    pub shown: String,
    /// Side B of the split view, when comparing.
    pub compare: Option<String>,
    /// The page the rendering below belongs to.
    page: Option<(String, String)>,
    pub rendering: Option<Rendering>,
    job: Option<Job>,
    /// Last render failure of the current page (shown, not retried until asked).
    pub error: Option<String>,
}

impl Filters {
    pub fn new(setup: Setup) -> Filters {
        Filters { setup, shown: ORIGINAL.into(), compare: None, page: None, rendering: None, job: None, error: None }
    }

    pub fn enabled(&self) -> bool {
        self.setup.mode != Mode::Off
    }

    /// Something other than the plain page is wanted.
    pub fn active(&self) -> bool {
        self.shown != ORIGINAL || self.compare.is_some()
    }

    pub fn rendering_now(&self) -> bool {
        self.job.is_some()
    }

    /// Original first, then the filters: the built-in catalogue (known before anything is
    /// rendered), or what the cached rendering lists.
    pub fn choices(&self) -> Vec<Choice> {
        let mut v = vec![Choice { id: ORIGINAL.into(), label: "Original".into(), group: "original".into() }];
        match self.setup.mode {
            Mode::Off => {}
            Mode::Builtin => v.extend(ws_filters::FILTERS.iter().map(|f| Choice { id: f.id.into(), label: f.label.into(), group: f.group.into() })),
            Mode::External => {
                if let Some(r) = &self.rendering {
                    v.extend(r.layers.iter().filter(|l| l.id != ORIGINAL).map(|l| Choice { id: l.id.clone(), label: l.label.clone(), group: l.group.clone() }));
                }
            }
        }
        v
    }

    pub fn label(&self, id: &str) -> String {
        self.choices().into_iter().find(|c| c.id == id).map_or_else(|| id.to_string(), |c| c.label)
    }

    /// The layer's description (from the rendering, else the catalogue).
    pub fn info(&self, id: &str) -> Option<String> {
        if id == ORIGINAL {
            return Some("The page image as imported, without any filter.".into());
        }
        let from_rendering = self.rendering.as_ref().and_then(|r| r.layers.iter().find(|l| l.id == id)).map(|l: &LayerMeta| l.info.clone());
        from_rendering.or_else(|| ws_filters::find(id).map(|f| f.info.to_string()))
    }

    /// Show `id` (on side A; with compare on, B moves out of the way when it was `id`).
    pub fn show(&mut self, id: &str) {
        if self.compare.as_deref() == Some(id) {
            self.compare = Some(self.shown.clone());
        }
        self.shown = id.to_string();
        if self.compare.as_deref() == Some(self.shown.as_str()) {
            self.compare = None;
        }
    }

    /// Compare `a` (left) with `b` (right).
    pub fn compare_pair(&mut self, a: &str, b: &str) {
        self.shown = a.to_string();
        self.compare = (a != b).then(|| b.to_string());
    }

    /// Compare on (with the next layer after the shown one) or off.
    pub fn toggle_compare(&mut self) {
        if self.compare.is_some() {
            self.compare = None;
            return;
        }
        let ids: Vec<String> = self.choices().into_iter().map(|c| c.id).collect();
        let i = ids.iter().position(|x| *x == self.shown).unwrap_or(0);
        let other = ids.get(i + 1).or_else(|| i.checked_sub(1).and_then(|j| ids.get(j))).cloned();
        if let Some(o) = other {
            // the original on the left is the usual comparison
            if self.shown == ORIGINAL {
                self.compare = Some(o);
            } else {
                self.compare = Some(ORIGINAL.into());
            }
        }
    }

    /// The next (`step` = 1) or previous layer, clamped at the ends.
    pub fn step(&mut self, step: isize) {
        let ids: Vec<String> = self.choices().into_iter().map(|c| c.id).collect();
        if ids.is_empty() {
            return;
        }
        let i = ids.iter().position(|x| *x == self.shown).unwrap_or(0) as isize;
        let j = (i + step).clamp(0, ids.len() as isize - 1) as usize;
        let id = ids[j].clone();
        self.show(&id);
    }

    /// Follow the page shown: take what is cached for it, and (built-in set, a filter wanted)
    /// start rendering what is missing. Call every frame; cheap when nothing changed.
    pub fn sync(&mut self, page: Option<&Page>) {
        let Some(page) = page else {
            self.page = None;
            self.rendering = None;
            return;
        };
        let id = (page.manuscript.clone(), page.page.clone());
        if self.page.as_ref() != Some(&id) {
            self.page = Some(id.clone());
            self.error = None;
            self.rendering = self.lookup(page);
        }
        self.poll();
        if self.enabled() && self.active() && self.missing() && self.job.is_none() && self.error.is_none() && self.setup.mode == Mode::Builtin {
            self.start(page);
        }
    }

    fn lookup(&self, page: &Page) -> Option<Rendering> {
        let r = match self.setup.mode {
            Mode::Off => None,
            Mode::Builtin => cached(&self.setup.cache_root, &page.manuscript, &page.page, builtin_key(page).as_deref()),
            Mode::External => cached(&self.setup.cache_root, &page.manuscript, &page.page, None),
        };
        if let Some(r) = &r {
            // looked at now: the cache size limit keeps it longest
            touch_rendering(&self.setup.cache_root.join(&page.manuscript).join(&page.page).join(&r.key));
        }
        r
    }

    /// What to render: the presets alone (quick) when only presets are wanted and nothing is
    /// rendered yet, else every filter.
    fn render_set(&self) -> Option<Vec<String>> {
        let is_preset = |id: &str| id == ORIGINAL || ws_filters::PRESETS.contains(&id);
        let only_presets = is_preset(&self.shown) && self.compare.as_deref().is_none_or(is_preset);
        (only_presets && self.rendering.is_none()).then(|| ws_filters::PRESETS.iter().map(|s| s.to_string()).collect())
    }

    /// A wanted layer is not in the rendering.
    fn missing(&self) -> bool {
        let have = |id: &str| id == ORIGINAL || self.rendering.as_ref().is_some_and(|r| r.layers.iter().any(|l| l.id == id));
        !have(&self.shown) || self.compare.as_deref().is_some_and(|c| !have(c))
    }

    fn start(&mut self, page: &Page) {
        let (tx, rx) = channel();
        let (root, library, page) = (self.setup.cache_root.clone(), self.setup.library_dir.clone(), page.clone());
        let id = (page.manuscript.clone(), page.page.clone());
        let (only, max_cache) = (self.render_set(), self.setup.max_cache);
        let spawned = std::thread::Builder::new().name("ws-native-filters".into()).spawn(move || {
            let r = render_builtin(&root, &library, &page, only.as_deref(), None);
            if let (Ok(_), Some(max)) = (&r, max_cache) {
                enforce_cache_limit(&root, max, Some((&page.manuscript, &page.page)));
            }
            let _ = tx.send(r);
        });
        match spawned {
            Ok(_) => self.job = Some((id, rx)),
            Err(e) => self.error = Some(format!("cannot start the render: {e}")),
        }
    }

    /// Take a finished render. Returns true when something arrived.
    pub fn poll(&mut self) -> bool {
        let Some((id, rx)) = &self.job else { return false };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the render stopped".into()),
        };
        let mine = self.page.as_ref() == Some(id);
        self.job = None;
        if mine {
            match result {
                Ok(r) => self.rendering = Some(r),
                Err(e) => {
                    crate::applog::error(format!("filters: {e}"));
                    self.error = Some(e);
                }
            }
        }
        true
    }

    /// Try again after a failure.
    pub fn retry(&mut self) {
        self.error = None;
    }

    /// The rendering key and whether it has `id` (the original needs none).
    pub fn layer_key(&self, id: &str) -> Option<&str> {
        let r = self.rendering.as_ref()?;
        r.layers.iter().any(|l| l.id == id).then_some(r.key.as_str())
    }

    /// One line for the status bar, when there is something to say.
    pub fn status(&self) -> Option<String> {
        if !self.active() {
            return None;
        }
        if self.job.is_some() {
            return Some("Rendering filters for this page…".into());
        }
        if let Some(e) = &self.error {
            return Some(format!("Filters: {e}"));
        }
        if self.setup.mode == Mode::External && self.missing() {
            return Some("This filter is not rendered for this page yet; open the page's Filters view in the browser to render it.".into());
        }
        None
    }
}

// ---------------------------------------------------------------------------------- UI

/// While comparing: the picker of side B over the bottom-left corner of the viewer (`rect`; side
/// A is picked on the view toolbar), and the A/B labels of the split (`split`: the divider as a
/// fraction of the width).
pub fn overlay_ui(ui: &mut egui::Ui, f: &mut Filters, rect: egui::Rect, split: f32) {
    use crate::theme::{palette, tokens};
    use egui_phosphor::regular as ic;
    if !f.enabled() {
        return;
    }
    let p = palette(ui);
    let t = tokens();
    let choices = f.choices();
    let frame = egui::Frame::NONE.fill(p.overlay.color()).corner_radius(egui::CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(t.space.s2 as i8, t.space.s1 as i8));
    let pick = |ui: &mut egui::Ui, salt: &str, current: &str, label: &str| -> Option<String> {
        let mut chosen = None;
        egui::ComboBox::from_id_salt(("filter-pick", salt)).selected_text(label).width(200.0).show_ui(ui, |ui| {
            let mut group = String::new();
            for c in &choices {
                if c.group != group {
                    group = c.group.clone();
                    if c.id != ORIGINAL {
                        ui.separator();
                    }
                }
                if ui.selectable_label(c.id == current, &c.label).clicked() {
                    chosen = Some(c.id.clone());
                }
            }
        });
        chosen
    };
    let at = rect.left_bottom() + egui::vec2(t.space.s3, -t.space.s3 - 76.0);
    egui::Area::new(ui.id().with("filter-bar")).order(egui::Order::Foreground).fixed_pos(at).constrain_to(rect).show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                // side A is picked on the view toolbar; this picks side B of the split
                ui.label(egui::RichText::new(format!("{}  Compare with", ic::SQUARE_SPLIT_HORIZONTAL)).color(p.text_muted.color()));
                if let Some(b) = f.compare.clone() {
                    if let Some(id) = pick(ui, "b", &b, &f.label(&b)) {
                        let a = f.shown.clone();
                        f.compare_pair(&a, &id);
                    }
                    if let Some(info) = f.info(&b) {
                        ui.label(egui::RichText::new(ic::INFO).color(p.text_muted.color())).on_hover_text(info);
                    }
                }
                if f.error.is_some() && ui.button("Retry").on_hover_text("Render the filters of this page again").clicked() {
                    f.retry();
                }
                if f.rendering_now() {
                    ui.spinner();
                }
            });
        });
    });
    if let Some(b) = f.compare.clone() {
        let divider = rect.min.x + crate::viewer::clamp_split(split) * rect.width();
        let font = egui::FontId::proportional(t.typ.caption.size);
        let tag = |text: String, anchor: egui::Pos2, align: egui::Align2| {
            let galley = ui.painter().layout_no_wrap(text, font.clone(), p.text.color());
            let r = align.anchor_size(anchor, galley.size()).expand2(egui::vec2(8.0, 4.0));
            ui.painter().rect_filled(r, egui::CornerRadius::same(6), p.overlay.color());
            ui.painter().galley(r.min + egui::vec2(8.0, 4.0), galley, p.text.color());
        };
        let y = rect.max.y - t.space.s3 - 12.0;
        tag(format!("A  {}", f.label(&f.shown)), egui::pos2(divider - 12.0, y), egui::Align2::RIGHT_CENTER);
        tag(format!("B  {}", f.label(&b)), egui::pos2(divider + 12.0, y), egui::Align2::LEFT_CENTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builtin(dir: &std::path::Path) -> Filters {
        Filters::new(Setup { mode: Mode::Builtin, cache_root: dir.join("cache"), library_dir: dir.join("library"), max_cache: None })
    }

    #[test]
    fn choices_start_with_the_original_and_list_the_builtin_set() {
        let dir = tempfile::tempdir().unwrap();
        let f = builtin(dir.path());
        let c = f.choices();
        assert_eq!(c[0].id, ORIGINAL);
        assert_eq!(c.len(), ws_filters::FILTERS.len() + 1);
        assert!(c.iter().any(|x| x.id == "local-contrast"));
        assert_eq!(f.label("false-colour"), "False colour (decorrelation stretch)");
        assert!(f.info("invert").unwrap().contains("negative"));
        let off = Filters::new(Setup { mode: Mode::Off, ..f.setup.clone() });
        assert!(!off.enabled() && off.choices().len() == 1);
    }

    #[test]
    fn stepping_and_comparing() {
        let dir = tempfile::tempdir().unwrap();
        let mut f = builtin(dir.path());
        assert!(!f.active());
        f.step(-1);
        assert_eq!(f.shown, ORIGINAL, "clamped at the start");
        f.step(1);
        assert_eq!(f.shown, ws_filters::FILTERS[0].id);
        assert!(f.active());
        f.toggle_compare();
        assert_eq!(f.compare.as_deref(), Some(ORIGINAL), "a filter is compared with the original");
        f.show(ORIGINAL);
        assert_eq!((f.shown.as_str(), f.compare.as_deref()), (ORIGINAL, Some(ws_filters::FILTERS[0].id)), "picking B's layer for A swaps them");
        f.toggle_compare();
        assert_eq!(f.compare, None);
        f.toggle_compare();
        assert_eq!(f.compare.as_deref(), Some(ws_filters::FILTERS[0].id), "from the original: compare with the next layer");
        f.compare_pair("invert", "invert");
        assert_eq!((f.shown.as_str(), f.compare.as_deref()), ("invert", None), "a layer is not compared with itself");
        f.compare_pair(ORIGINAL, "local-contrast");
        assert_eq!(f.compare.as_deref(), Some("local-contrast"));
        for _ in 0..40 {
            f.step(1);
        }
        assert_eq!(f.shown, ws_filters::FILTERS.last().unwrap().id, "clamped at the end");
    }

    #[test]
    fn renders_a_missing_page_off_the_ui_thread_then_finds_it_cached() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("library/ms")).unwrap();
        image::RgbImage::from_fn(64, 40, |x, y| image::Rgb([x as u8 * 4, y as u8 * 6, 90])).save(root.join("library/ms/p.png")).unwrap();
        let page = Page {
            manuscript: "m".into(),
            page: "p".into(),
            label: "p".into(),
            order: 1,
            image: ws_core::ImageVersion { sha256: "feedbeef00".into(), width: 64, height: 40, rel_path: "ms/p.png".into() },
        };
        let mut f = builtin(&root);
        f.sync(Some(&page));
        assert!(!f.rendering_now(), "nothing is rendered while the original is shown");
        f.show("invert");
        f.sync(Some(&page));
        assert!(f.rendering_now());
        assert!(f.status().unwrap().contains("Rendering"));
        for _ in 0..600 {
            if f.poll() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!f.rendering_now() && f.error.is_none(), "{:?}", f.error);
        let key = f.layer_key("invert").unwrap().to_string();
        assert!(key.starts_with("builtin-") && f.layer_key("nope").is_none());
        assert!(f.status().is_none());
        // another app instance finds it in the cache
        let mut g = builtin(&root);
        g.show("invert");
        g.sync(Some(&page));
        assert!(!g.rendering_now() && g.layer_key("invert") == Some(key.as_str()));
    }

    #[test]
    fn a_failed_render_is_reported_and_not_retried_until_asked() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("library")).unwrap();
        let page = Page {
            manuscript: "m".into(),
            page: "p".into(),
            label: "p".into(),
            order: 1,
            image: ws_core::ImageVersion { sha256: "00ff".into(), width: 5, height: 5, rel_path: "missing.png".into() },
        };
        let mut f = builtin(&root);
        f.show("grayscale");
        f.sync(Some(&page));
        for _ in 0..300 {
            if f.poll() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(f.error.as_deref(), Some("page image unavailable"));
        f.sync(Some(&page));
        assert!(!f.rendering_now(), "not retried by itself");
        f.retry();
        f.sync(Some(&page));
        assert!(f.rendering_now());
    }
}

//! Top-level state: the library (manuscripts and pages), the viewer, page navigation with
//! prefetch, the workspace (dock layout, toolbars, theme) and the command registry. Drawing a
//! frame is in `frame.rs`, running commands in `commands/run.rs`, automation in `automate.rs`.
use crate::addons::Addons;
use crate::commands::{core::core, Ctx, Registry};
use crate::dialogs::{palette::Palette, SaveLayout};
use crate::import::ImportUi;
use crate::overlay::{gpu::OverlayGpu, Overlays};
use crate::panels::{inspector::MetaLoader, page_data::PageDataLoader, LogView};
use crate::theme::{self, ThemePref};
use crate::toolbar::editor::Editor;
use crate::viewer::Viewer;
use crate::workspace::persist::{from_saved, Saver, UiState};
use crate::workspace::{presets, Panel, Workspace};
use crate::RunOptions;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ws_core::{Manuscript, Page};
use ws_store::Store;
use ws_tiles::{PyramidInfo, TileCache, TileError};

/// Pages on each side of the current one kept ready.
const NEIGHBOUR_DEPTH: usize = 2;

/// A pyramid being built off the UI thread: the page index and where the result arrives.
type Building = (usize, Receiver<Result<Arc<PyramidInfo>, TileError>>);

pub struct NativeApp {
    pub(crate) store: Store,
    pub(crate) tiles: TileCache,
    pub(crate) manuscripts: Vec<Manuscript>,
    pub(crate) ms: usize,
    pub(crate) pages: Vec<Page>,
    pub(crate) current: Option<usize>,
    pub(crate) viewer: Viewer,
    pub(crate) overlays: Overlays,
    /// The image filter shown (or the two compared), and their renderings.
    pub(crate) filters: crate::filters::Filters,
    pub(crate) addons: Addons,
    pub(crate) import: ImportUi,
    pub(crate) building: Option<Building>,
    pub(crate) status: String,
    pub(crate) opts: RunOptions,
    pub(crate) tour: Vec<(String, Duration, Duration)>,
    pub(crate) settled_frames: u32,
    pub(crate) shot_requested: bool,
    // Workspace and commands.
    pub(crate) registry: Registry,
    pub(crate) cmd_ctx: Ctx,
    /// Commands chosen this frame, run after drawing.
    pub(crate) queue: Vec<String>,
    pub(crate) ws: Workspace,
    pub(crate) ui_state: UiState,
    pub(crate) saver: Saver,
    pub(crate) last_save: Instant,
    pub(crate) palette: Palette,
    pub(crate) sheet_open: bool,
    pub(crate) save_layout: SaveLayout,
    pub(crate) toolbar_editor: Editor,
    pub(crate) page_data: PageDataLoader,
    pub(crate) meta: MetaLoader,
    pub(crate) log: LogView,
    /// The page row a context menu was opened on.
    pub(crate) pages_target: Option<usize>,
    /// Scroll the page list to this row on the next frame.
    pub(crate) scroll_pages: Option<usize>,
    pub(crate) dyn_sig: u64,
    /// The viewer's rectangle last frame (where a torn-off panel appears).
    pub(crate) viewer_rect: Option<egui::Rect>,
    /// Automation: tear this panel off once the first frame is laid out.
    pub(crate) float_pending: Option<Panel>,
    pub(crate) thumbs: crate::panels::thumbs::Thumbs,
    pub(crate) events: crate::library::EventWatch,
    /// Another app has this data directory open (from the instance lock).
    pub(crate) other_instance: bool,
    pub(crate) script: Option<crate::script::run::Runner>,
}

impl NativeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store, tiles: TileCache, overlay_cache: ws_overlay::OverlayCache, addons: Addons, opts: RunOptions, import: ImportUi) -> NativeApp {
        theme::install_fonts(&cc.egui_ctx);
        let viewer = Viewer::new(tiles.clone(), &cc.egui_ctx, opts.texture_budget);
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            OverlayGpu::install(rs);
        }
        let overlays = Overlays::new(store.clone(), overlay_cache, &opts.overlays);
        let manuscripts = store.list_manuscripts().unwrap_or_default();
        let (mut ui_state, problem) = opts.ui_dir.as_deref().map(UiState::load).unwrap_or_default();
        if let Some(p) = problem {
            crate::applog::warn(p);
        }
        if let Some(t) = opts.theme {
            ui_state.theme = t;
        }
        ui_state.reduced_motion |= opts.reduced_motion;
        theme::apply(&cc.egui_ctx, ui_state.theme, ui_state.reduced_motion);
        let addon_ids: Vec<String> = addons.list().into_iter().map(|(id, _)| id).collect();
        let known = |a: &str| addon_ids.iter().any(|x| x == a);
        let dock = match opts.layout.as_deref() {
            Some(name) if presets::is_preset(name) => presets::build(name, &addon_ids),
            Some(name) => ui_state.saved.get(name).and_then(|d| from_saved(d, known)).unwrap_or_else(|| presets::build(presets::DEFAULT, &addon_ids)),
            None => ui_state.layout.as_ref().and_then(|d| from_saved(d, known)).unwrap_or_else(|| presets::build(presets::DEFAULT, &addon_ids)),
        };
        let saver = Saver::new(opts.persist.then(|| opts.ui_dir.clone()).flatten(), ui_state.to_json());
        let float_pending = opts.float.as_deref().and_then(|f| Panel::parse(f, known));
        let mut app = NativeApp {
            page_data: PageDataLoader::new(store.clone()),
            thumbs: crate::panels::thumbs::Thumbs::new(tiles.clone(), &cc.egui_ctx),
            events: crate::library::EventWatch::start(store.clone(), &cc.egui_ctx),
            other_instance: opts.other_instance,
            script: opts.script.clone().map(crate::script::run::Runner::new),
            meta: MetaLoader::new(opts.library_dir.clone()),
            store,
            tiles,
            manuscripts,
            ms: 0,
            pages: Vec::new(),
            current: None,
            viewer,
            overlays,
            filters: crate::filters::Filters::new(opts.filters.clone()),
            addons,
            import,
            building: None,
            status: String::new(),
            tour: Vec::new(),
            settled_frames: 0,
            shot_requested: false,
            registry: Registry::new(core()),
            cmd_ctx: Ctx::default(),
            queue: Vec::new(),
            ws: Workspace::new(dock),
            ui_state,
            saver,
            last_save: Instant::now(),
            palette: Palette::default(),
            sheet_open: false,
            save_layout: SaveLayout::default(),
            toolbar_editor: Editor::default(),
            log: LogView::default(),
            pages_target: None,
            scroll_pages: None,
            dyn_sig: 0,
            viewer_rect: None,
            float_pending,
            opts,
        };
        // An add-on waiting for approval shows its card even if its panel is not in the layout.
        for id in app.addons.pending() {
            let p = Panel::Addon(id);
            if !app.ws.has(&p) {
                app.ws.add(p);
            }
        }
        if let Some(q) = app.opts.palette.clone() {
            app.palette.open(crate::dialogs::palette::Mode::Commands, &q);
        }
        let (want_ms, want_page) = match app.opts.page.as_deref().and_then(|s| s.split_once('/')) {
            Some((m, p)) => (Some(m.to_string()), Some(p.to_string())),
            None => (None, None),
        };
        if let Some(m) = want_ms {
            app.ms = app.manuscripts.iter().position(|x| x.slug == m).unwrap_or(0);
        }
        app.select_manuscript(app.ms);
        if let Some(p) = want_page {
            if let Some(i) = app.pages.iter().position(|x| x.page == p) {
                app.open_page(i);
            }
        }
        crate::applog::info(format!("{} manuscript(s) in the library", app.manuscripts.len()));
        app
    }

    pub(crate) fn select_manuscript(&mut self, i: usize) {
        self.ms = i;
        self.pages = self.manuscripts.get(i).and_then(|m| self.store.list_pages(&m.slug).ok()).unwrap_or_default();
        self.current = None;
        if !self.pages.is_empty() {
            self.open_page(0);
        }
    }

    pub(crate) fn open_page(&mut self, i: usize) {
        let Some(page) = self.pages.get(i).cloned() else { return };
        self.current = Some(i);
        self.scroll_pages = Some(i);
        match self.tiles.original(&page) {
            Ok(info) => self.show(i, page, info),
            Err(TileError::Missing(_) | TileError::Stale(_)) => {
                // Build once from the mirrored original, off the UI thread.
                self.status = format!("Preparing {} …", page.label);
                let (tx, rx) = channel();
                let tiles = self.tiles.clone();
                let id_url = format!("/iiif/{}/{}", page.manuscript, page.page);
                std::thread::spawn(move || {
                    let _ = tx.send(tiles.ensure_original(&page, &id_url));
                });
                self.building = Some((i, rx));
            }
            Err(e) => {
                self.status = format!("{}: {e}", page.label);
                crate::applog::error(self.status.clone());
            }
        }
    }

    fn show(&mut self, i: usize, page: Page, info: Arc<PyramidInfo>) {
        let neighbours: Vec<Arc<PyramidInfo>> =
            ws_tiles::neighbours(&self.pages, i, NEIGHBOUR_DEPTH).into_iter().filter_map(|p| self.tiles.original(p).ok()).collect();
        self.tiles.prefetch(neighbours.clone());
        self.status = String::new();
        self.viewer.open(page, info, neighbours);
        self.settled_frames = 0;
    }

    pub(crate) fn step(&mut self, delta: isize) {
        if let Some(i) = self.current {
            let j = i as isize + delta;
            if j >= 0 && (j as usize) < self.pages.len() {
                self.open_page(j as usize);
            }
        }
    }

    pub(crate) fn poll_build(&mut self) {
        let Some((i, rx)) = &self.building else { return };
        let i = *i;
        match rx.try_recv() {
            Ok(Ok(info)) => {
                self.building = None;
                if self.current == Some(i) {
                    let page = self.pages[i].clone();
                    self.show(i, page, info);
                }
            }
            Ok(Err(e)) => {
                self.building = None;
                self.status = e.to_string();
                crate::applog::error(format!("tiles: {e}"));
            }
            Err(_) => {}
        }
    }

    /// The state commands depend on, taken once per frame.
    pub(crate) fn command_ctx(&mut self, dark: bool) -> Ctx {
        let page_open = self.viewer.page().is_some();
        Ctx {
            focused: self.ws.focused(),
            open_panels: self.ws.panels(),
            has_manuscript: !self.manuscripts.is_empty(),
            page_open,
            has_prev: page_open && self.current.is_some_and(|i| i > 0),
            has_next: page_open && self.current.is_some_and(|i| i + 1 < self.pages.len()),
            selection: self.overlays.selection.is_some(),
            layers: self.overlays.layers.iter().map(|l| l.layer.clone()).collect(),
            layers_on: self.overlays.layers.iter().filter(|l| self.overlays.is_on(&l.layer)).map(|l| l.layer.clone()).collect(),
            filters: page_open && self.filters.enabled(),
            filter_shown: self.filters.shown.clone(),
            comparing: self.filters.compare.is_some(),
            mirror: self.viewer.mirror,
            theme: self.ui_state.theme,
            dark,
            reduced_motion: self.ui_state.reduced_motion,
            perf: self.ui_state.perf,
            web: self.opts.web_url.is_some(),
            jobs_finished: self.import.any_finished(),
            pending_addons: !self.addons.pending().is_empty(),
            log_lines: crate::applog::len() > 0,
        }
    }

    /// Follow the page with the filter renderings and show the chosen layers in the viewer
    /// (the original while a filter is still being rendered).
    pub(crate) fn sync_filters(&mut self) {
        let page = self.viewer.page().cloned();
        self.filters.sync(page.as_ref());
        let Some(page) = page else { return };
        let pyramid = |id: &str| -> Option<Arc<PyramidInfo>> {
            if id == crate::filters::ORIGINAL {
                return self.tiles.original(&page).ok();
            }
            let key = self.filters.layer_key(id)?;
            self.tiles.layer(&page.manuscript, &page.page, key, id).ok()
        };
        let a = pyramid(&self.filters.shown.clone()).or_else(|| pyramid(crate::filters::ORIGINAL));
        let b = self.filters.compare.clone().and_then(|c| pyramid(&c));
        if let Some(a) = a {
            self.viewer.set_layers(a, b);
        }
    }

    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, pref: ThemePref, reduced_motion: bool) {
        self.ui_state.theme = pref;
        self.ui_state.reduced_motion = reduced_motion;
        theme::apply(ctx, pref, reduced_motion);
    }

    /// Keep the workspace file current (throttled; the write happens on a worker thread).
    pub(crate) fn persist(&mut self, force: bool) {
        if !force && self.last_save.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_save = Instant::now();
        self.ui_state.layout = Some(crate::workspace::persist::to_saved(&self.ws.dock));
        self.saver.save(&self.ui_state);
    }
}

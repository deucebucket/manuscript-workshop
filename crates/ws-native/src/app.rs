//! Top-level state: the library (manuscripts and pages), the viewer, page navigation with
//! prefetch, and the optional automation used for benchmarks and screenshots.
use crate::addons::Addons;
use crate::overlay::{gpu::OverlayGpu, Overlays};
use crate::viewer::Viewer;
use crate::RunOptions;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;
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
    pub(crate) addons: Addons,
    building: Option<Building>,
    pub(crate) status: String,
    opts: RunOptions,
    tour: Vec<(String, Duration, Duration)>,
    settled_frames: u32,
    shot_requested: bool,
}

impl NativeApp {
    pub fn new(cc: &eframe::CreationContext<'_>, store: Store, tiles: TileCache, overlay_cache: ws_overlay::OverlayCache, addons: Addons, opts: RunOptions) -> NativeApp {
        let viewer = Viewer::new(tiles.clone(), &cc.egui_ctx, opts.texture_budget);
        if let Some(rs) = cc.wgpu_render_state.as_ref() {
            OverlayGpu::install(rs);
        }
        let overlays = Overlays::new(store.clone(), overlay_cache, &opts.overlays);
        let manuscripts = store.list_manuscripts().unwrap_or_default();
        let mut app = NativeApp {
            store,
            tiles,
            manuscripts,
            ms: 0,
            pages: Vec::new(),
            current: None,
            viewer,
            overlays,
            addons,
            building: None,
            status: String::new(),
            opts,
            tour: Vec::new(),
            settled_frames: 0,
            shot_requested: false,
        };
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
        match self.tiles.original(&page) {
            Ok(info) => self.show(i, page, info),
            Err(TileError::Missing(_) | TileError::Stale(_)) => {
                // Build once from the mirrored original, off the UI thread.
                self.status = format!("building tiles for {} ...", page.label);
                let (tx, rx) = channel();
                let tiles = self.tiles.clone();
                let id_url = format!("/iiif/{}/{}", page.manuscript, page.page);
                std::thread::spawn(move || {
                    let _ = tx.send(tiles.ensure_original(&page, &id_url));
                });
                self.building = Some((i, rx));
            }
            Err(e) => self.status = format!("{}: {e}", page.label),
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

    fn poll_build(&mut self) {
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
            }
            Err(_) => {}
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        let (prev, next, home, mirror, ovl) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowLeft) || i.key_pressed(Key::PageUp),
                i.key_pressed(Key::ArrowRight) || i.key_pressed(Key::PageDown),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::M),
                i.key_pressed(Key::O),
            )
        });
        if ovl {
            self.overlays.toggle_all();
        }
        if prev {
            self.step(-1);
        }
        if next {
            self.step(1);
        }
        if home {
            self.viewer.fit();
        }
        if mirror {
            self.viewer.mirror = !self.viewer.mirror;
        }
    }

    /// Benchmark tour and screenshot automation (command-line options only).
    fn automate(&mut self, ctx: &egui::Context) {
        if !self.viewer.is_settled() || self.building.is_some() || !self.overlays.settled() {
            self.settled_frames = 0;
            return;
        }
        self.settled_frames += 1;
        ctx.request_repaint();
        if self.settled_frames < 3 {
            return;
        }
        if self.opts.tour > 0 {
            let t = self.viewer.timings();
            if let (Some(p), Some(f), Some(page)) = (t.first_paint, t.full_view, self.viewer.page()) {
                if self.tour.last().map(|x| &x.0) != Some(&page.page) {
                    let ovl: Vec<String> = self
                        .overlays
                        .timings()
                        .iter()
                        .map(|(l, n, pts, build, vis)| format!("{{\"layer\": {l:?}, \"items\": {n}, \"points\": {pts}, \"build_ms\": {build:.1}, \"visible_ms\": {:.1}}}", vis.unwrap_or(-1.0)))
                        .collect();
                    println!("{{\"page\": {:?}, \"first_paint_ms\": {:.1}, \"full_view_ms\": {:.1}, \"overlays\": [{}]}}", page.page, p.as_secs_f64() * 1e3, f.as_secs_f64() * 1e3, ovl.join(", "));
                    self.tour.push((page.page.clone(), p, f));
                }
            }
            if self.tour.len() >= self.opts.tour || self.current.is_some_and(|i| i + 1 >= self.pages.len()) {
                self.opts.tour = 0;
                let n = self.tour.len().max(1) as f64;
                let avg = |f: fn(&(String, Duration, Duration)) -> Duration| self.tour.iter().map(|x| f(x).as_secs_f64() * 1e3).sum::<f64>() / n;
                println!("{{\"pages\": {}, \"avg_first_paint_ms\": {:.1}, \"avg_full_view_ms\": {:.1}}}", self.tour.len(), avg(|x| x.1), avg(|x| x.2));
                if self.opts.screenshot.is_none() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else {
                self.step(1);
            }
            return;
        }
        if let (Some(_), false) = (self.opts.screenshot.as_ref(), self.shot_requested) {
            if !self.overlays_ready() {
                return;
            }
            self.shot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            ctx.request_repaint();
        }
    }

    /// Save the screenshot asked for in [`Self::automate`] when it arrives, then quit.
    fn take_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.opts.screenshot.clone() else { return };
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        let Some(img) = shot else { return };
        let [w, h] = img.size;
        let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
        match image::RgbaImage::from_raw(w as u32, h as u32, rgba).map(|i| i.save(&path)) {
            Some(Ok(())) => eprintln!("ws-native: screenshot written to {}", path.display()),
            other => eprintln!("ws-native: screenshot failed: {other:?}"),
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn overlays_ready(&self) -> bool {
        self.overlays.settled()
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let names: Vec<String> = self.manuscripts.iter().map(|m| m.title.clone()).collect();
            let mut ms = self.ms;
            egui::ComboBox::from_id_salt("manuscript")
                .selected_text(names.get(ms).cloned().unwrap_or_else(|| "no manuscripts".into()))
                .show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut ms, i, n);
                    }
                });
            if ms != self.ms {
                self.select_manuscript(ms);
            }
            if ui.button("◀").on_hover_text("Previous page (←, PgUp)").clicked() {
                self.step(-1);
            }
            if let Some(p) = self.viewer.page() {
                ui.strong(&p.label);
            }
            if ui.button("▶").on_hover_text("Next page (→, PgDn)").clicked() {
                self.step(1);
            }
            if ui.button("Fit").on_hover_text("Fit the page (Home)").clicked() {
                self.viewer.fit();
            }
            ui.toggle_value(&mut self.viewer.mirror, "Mirror").on_hover_text("Show the page mirrored (M)");
            ui.separator();
            let (n, bytes, pending) = self.viewer.stats();
            let t = self.viewer.timings();
            let ms_of = |d: Option<Duration>| d.map_or("-".to_string(), |d| format!("{:.0} ms", d.as_secs_f64() * 1e3));
            ui.weak(format!(
                "view {} · {} textures {:.0} MiB · {} loading · tile cache {:.0} MiB",
                ms_of(t.full_view),
                n,
                bytes as f64 / 1048576.0,
                pending,
                self.tiles.memory_bytes() as f64 / 1048576.0
            ));
            if !self.status.is_empty() {
                ui.colored_label(egui::Color32::from_rgb(230, 180, 80), &self.status);
            }
        });
    }

    fn page_list(&mut self, ui: &mut egui::Ui) {
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let mut clicked = None;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, self.pages.len(), |ui, range| {
            for i in range {
                let selected = self.current == Some(i);
                if ui.selectable_label(selected, &self.pages[i].label).clicked() {
                    clicked = Some(i);
                }
            }
        });
        if let Some(i) = clicked {
            self.open_page(i);
        }
    }
}

impl eframe::App for NativeApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let rs = frame.wgpu_render_state().cloned();
        self.poll_build();
        self.keys(&ctx);
        if let Some(p) = self.viewer.page().cloned() {
            self.overlays.set_page(rs.as_ref(), &p.manuscript, &p.page);
            self.addons.set_page(&p.manuscript, &p.page);
        }
        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::left("pages").default_size(140.0).resizable(true).show(ui, |ui| self.page_list(ui));
        egui::Panel::right("layers").default_size(240.0).resizable(true).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                self.overlays.panel(ui);
                ui.separator();
                ui.heading("Add-ons");
                self.addons.ui(ui);
            });
        });
        egui::CentralPanel::no_frame().show(ui, |ui| match self.viewer.ui(ui) {
            Some((response, placement)) => {
                self.overlays.draw(ui, rs.as_ref(), &placement);
                if response.clicked() {
                    if let Some(at) = response.interact_pointer_pos() {
                        self.overlays.click(&placement, at, ctx.pixels_per_point());
                    }
                }
            }
            None => {
                ui.centered_and_justified(|ui| ui.label("No page"));
            }
        });
        self.take_screenshot(&ctx);
        self.automate(&ctx);
    }
}

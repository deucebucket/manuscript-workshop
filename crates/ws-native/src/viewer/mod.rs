//! The deep-zoom page viewer: tiles from the shared cache, decoded off the UI thread, drawn as
//! GPU textures with coarser levels under finer ones (so a page is never blank while it loads).
pub mod camera;
pub mod loader;
mod textures;

use camera::{pick_scale, Camera};
use egui::{pos2, Color32, Rect, Sense};
use loader::{Loader, Request, TileId};
use std::sync::Arc;
use std::time::{Duration, Instant};
use textures::TextureLru;
use ws_core::Page;
use ws_tiles::{PyramidInfo, TileCache};

/// Coarse levels of neighbouring pages kept ready: up to this many pixels on the longer side.
const NEIGHBOUR_SIDE: u32 = 1024;
/// Time spent uploading textures per frame, so a burst of decoded tiles never stalls a pan.
const UPLOAD_BUDGET: Duration = Duration::from_millis(6);

/// How a page is placed on screen this frame (overlays draw with the same transform).
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub rect: Rect,
    pub camera: Camera,
    pub mirror: bool,
}

impl Placement {
    /// Screen position of an image point.
    pub fn to_screen(self, x: f64, y: f64) -> egui::Pos2 {
        let x = if self.mirror { self.camera.image[0] - x } else { x };
        let v = self.camera.image_to_view([x, y], [self.rect.width() as f64, self.rect.height() as f64]);
        pos2(self.rect.min.x + v[0] as f32, self.rect.min.y + v[1] as f32)
    }

    /// Image point under a screen position.
    pub fn to_image(self, p: egui::Pos2) -> [f64; 2] {
        let v = [(p.x - self.rect.min.x) as f64, (p.y - self.rect.min.y) as f64];
        let mut q = self.camera.view_to_image(v, [self.rect.width() as f64, self.rect.height() as f64]);
        if self.mirror {
            q[0] = self.camera.image[0] - q[0];
        }
        q
    }
}

struct Open {
    page: Page,
    info: Arc<PyramidInfo>,
    camera: Camera,
    fitted: bool,
    /// The view size the page was last laid out in (a fitted page refits when it changes).
    last_view: [f64; 2],
    opened: Instant,
    first_paint: Option<Duration>,
    full_view: Option<Duration>,
}

/// Load timings of the current page.
#[derive(Debug, Clone, Copy, Default)]
pub struct Timings {
    pub first_paint: Option<Duration>,
    pub full_view: Option<Duration>,
}

pub struct Viewer {
    loader: Loader,
    textures: TextureLru,
    open: Option<Open>,
    neighbours: Vec<Arc<PyramidInfo>>,
    pub mirror: bool,
    /// Whether everything wanted for the current view is drawn.
    settled: bool,
    /// A zoom asked for by a command, applied on the next frame (about the view's centre).
    zoom_request: Option<Zoom>,
}

#[derive(Debug, Clone, Copy)]
enum Zoom {
    By(f64),
    /// One image pixel per physical screen pixel.
    Actual,
}

impl Viewer {
    pub fn new(cache: TileCache, ctx: &egui::Context, texture_budget: usize) -> Viewer {
        let ctx = ctx.clone();
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 6));
        Viewer {
            loader: Loader::new(cache, threads, move || ctx.request_repaint()),
            textures: TextureLru::new(texture_budget),
            open: None,
            neighbours: Vec::new(),
            mirror: false,
            settled: false,
            zoom_request: None,
        }
    }

    /// Show `page`; `neighbours` are the pyramids to keep ready for a quick page turn.
    pub fn open(&mut self, page: Page, info: Arc<PyramidInfo>, neighbours: Vec<Arc<PyramidInfo>>) {
        let camera = Camera::new([info.width as f64, info.height as f64]);
        self.open = Some(Open { page, info, camera, fitted: false, last_view: [0.0, 0.0], opened: Instant::now(), first_paint: None, full_view: None });
        self.neighbours = neighbours;
        self.settled = false;
    }

    pub fn page(&self) -> Option<&Page> {
        self.open.as_ref().map(|o| &o.page)
    }

    pub fn timings(&self) -> Timings {
        self.open.as_ref().map_or_else(Timings::default, |o| Timings { first_paint: o.first_paint, full_view: o.full_view })
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn fit(&mut self) {
        if let Some(o) = &mut self.open {
            o.fitted = false;
        }
    }

    /// Zoom in (`factor` > 1) or out about the centre of the view.
    pub fn zoom_by(&mut self, factor: f64) {
        self.zoom_request = Some(Zoom::By(factor));
    }

    /// Show the page at one image pixel per screen pixel.
    pub fn actual_pixels(&mut self) {
        self.zoom_request = Some(Zoom::Actual);
    }

    /// (textures held, their bytes, tiles pending)
    pub fn stats(&self) -> (usize, usize, usize) {
        (self.textures.len(), self.textures.bytes(), self.loader.pending())
    }

    fn upload(&mut self, ctx: &egui::Context) {
        let start = Instant::now();
        while start.elapsed() < UPLOAD_BUDGET {
            let Some(d) = self.loader.try_recv() else { break };
            match d.image {
                Ok(img) => {
                    let name = format!("tile-{}-{}-{}-{}", d.id.pyramid.page, d.id.scale, d.id.col, d.id.row);
                    let tex = ctx.load_texture(name, img, egui::TextureOptions::LINEAR);
                    self.textures.insert(d.id, tex);
                }
                Err(e) => eprintln!("ws-native: tile {}/{} s{} {},{}: {e}", d.id.pyramid.manuscript, d.id.pyramid.page, d.id.scale, d.id.col, d.id.row),
            }
        }
    }

    /// Draw the page in the available space and handle pan and zoom. `None` when no page is open.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<(egui::Response, Placement)> {
        let ctx = ui.ctx().clone();
        self.upload(&ctx);
        self.textures.next_frame();
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        let name = self.open.as_ref().map_or_else(|| "No page open".to_string(), |o| format!("Page image {}", o.page.label));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Other, true, &name));
        let open = self.open.as_mut()?;
        let view = [rect.width() as f64, rect.height() as f64];
        // A panel was resized, closed or torn off: a page shown whole stays whole.
        let was_fit = (open.camera.zoom - open.camera.fit_zoom(open.last_view)).abs() < 1e-9;
        if open.fitted && view != open.last_view && was_fit {
            open.fitted = false;
        }
        open.last_view = view;
        if !open.fitted && view[0] > 1.0 && view[1] > 1.0 {
            open.camera.fit(view);
            open.fitted = true;
        }
        if let Some(z) = self.zoom_request.take() {
            let factor = match z {
                Zoom::By(f) => f,
                Zoom::Actual => 1.0 / (ctx.pixels_per_point() as f64 * open.camera.zoom),
            };
            open.camera.zoom_about(factor, [view[0] / 2.0, view[1] / 2.0], view);
        }
        // Input: drag pans, wheel or pinch zooms about the pointer, double-click zooms in.
        let mirror_sign = if self.mirror { -1.0 } else { 1.0 };
        if response.dragged() {
            let d = response.drag_delta();
            open.camera.pan([d.x as f64 * mirror_sign, d.y as f64], view);
        }
        if let Some(pointer) = response.hover_pos() {
            let at = [(pointer.x - rect.min.x) as f64, (pointer.y - rect.min.y) as f64];
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll as f64 * 0.0025).exp() * pinch as f64;
            if (factor - 1.0).abs() > 1e-4 {
                let at = if self.mirror { [view[0] - at[0], at[1]] } else { at };
                open.camera.zoom_about(factor, at, view);
            }
            if response.double_clicked() {
                let at = if self.mirror { [view[0] - at[0], at[1]] } else { at };
                open.camera.zoom_about(2.0, at, view);
            }
        }
        open.camera.clamp(view);
        let placement = Placement { rect, camera: open.camera, mirror: self.mirror };

        // Which tiles: the target level for the view, every coarser level under it.
        let info = open.info.clone();
        let ppp = ui.ctx().pixels_per_point() as f64;
        let target = pick_scale(&info.scale_factors, open.camera.image_px_per_screen_px(ppp));
        let vis = open.camera.visible(view);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, crate::theme::palette(ui).canvas.color());
        let mut wanted: Vec<Request> = Vec::new();
        let mut target_missing = 0;
        let mut drew_any = false;
        let pyramid = Arc::new(info.key.clone());
        for &scale in info.scale_factors.iter().rev().filter(|&&s| s >= target) {
            let edge = (info.tile * scale) as f64;
            let (cols, rows) = info.grid(scale);
            let c0 = (vis[0] / edge).floor().max(0.0) as u32;
            let r0 = (vis[1] / edge).floor().max(0.0) as u32;
            let c1 = ((vis[2] / edge).ceil() as u32).min(cols);
            let r1 = ((vis[3] / edge).ceil() as u32).min(rows);
            let mut level: Vec<(f64, Request)> = Vec::new();
            for row in r0..r1 {
                for col in c0..c1 {
                    let id = TileId { pyramid: pyramid.clone(), scale, col, row };
                    let x0 = col as f64 * edge;
                    let y0 = row as f64 * edge;
                    let x1 = (x0 + edge).min(info.width as f64);
                    let y1 = (y0 + edge).min(info.height as f64);
                    match self.textures.get(&id) {
                        Some(tex) => {
                            let (a, b) = (placement.to_screen(x0, y0), placement.to_screen(x1, y1));
                            let r = Rect::from_two_pos(a, b);
                            let uv = if self.mirror { Rect::from_min_max(pos2(1.0, 0.0), pos2(0.0, 1.0)) } else { Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)) };
                            painter.image(tex, r, uv, Color32::WHITE);
                            drew_any = true;
                        }
                        None => {
                            if scale == target {
                                target_missing += 1;
                            }
                            let (cx, cy) = ((x0 + x1) / 2.0 - open.camera.center[0], (y0 + y1) / 2.0 - open.camera.center[1]);
                            level.push((cx * cx + cy * cy, Request { id, info: info.clone() }));
                        }
                    }
                }
            }
            level.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Coarse levels first (they cover the view at once), then the target from the centre out.
            wanted.extend(level.into_iter().map(|(_, r)| r));
        }
        if drew_any && open.first_paint.is_none() {
            open.first_paint = Some(open.opened.elapsed());
        }
        if target_missing == 0 && open.full_view.is_none() && drew_any {
            open.full_view = Some(open.opened.elapsed());
        }
        // Once the view is complete, get the neighbours' coarse levels ready.
        if wanted.is_empty() {
            for n in &self.neighbours {
                let np = Arc::new(n.key.clone());
                for (scale, col, row) in n.coarse_tiles(NEIGHBOUR_SIDE) {
                    let id = TileId { pyramid: np.clone(), scale, col, row };
                    if !self.textures.contains(&id) {
                        wanted.push(Request { id, info: n.clone() });
                    }
                }
            }
            for n in &self.neighbours {
                let np = Arc::new(n.key.clone());
                for (scale, col, row) in n.coarse_tiles(NEIGHBOUR_SIDE) {
                    self.textures.get(&TileId { pyramid: np.clone(), scale, col, row }); // keep them warm
                }
            }
        }
        self.settled = wanted.is_empty() && self.loader.pending() == 0;
        self.loader.set_wanted(wanted);
        if !self.settled {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        Some((response, placement))
    }
}

//! The deep-zoom page viewer: tiles from the shared cache, decoded off the UI thread, drawn as
//! GPU textures with coarser levels under finer ones (so a page is never blank while it loads).
//! The page can be shown through a filter layer (another pyramid of the same size), or two
//! pyramids side by side with a split divider that is dragged across the view.
pub mod camera;
pub mod loader;
pub mod orient;
mod textures;

use camera::{pick_scale, Camera};
use egui::{pos2, Color32, Rect, Sense};
use loader::{Loader, Request, TileId};
use orient::{bbox_clipped, Orient};
use std::sync::Arc;
use std::time::{Duration, Instant};
use textures::TextureLru;
use ws_core::Page;
use ws_tiles::{PyramidInfo, TileCache};

/// Coarse levels of neighbouring pages kept ready: up to this many pixels on the longer side.
const NEIGHBOUR_SIDE: u32 = 1024;
/// Time spent uploading textures per frame, so a burst of decoded tiles never stalls a pan.
const UPLOAD_BUDGET: Duration = Duration::from_millis(6);

/// How a page is placed on screen this frame (overlays draw with the same transform). The
/// camera works in the orientation's frame (see [`orient`]); `image` is the page size.
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub rect: Rect,
    pub camera: Camera,
    pub orient: Orient,
    pub image: [f64; 2],
}

impl Placement {
    fn view(&self) -> [f64; 2] {
        [self.rect.width() as f64, self.rect.height() as f64]
    }

    /// Screen position of an image point.
    pub fn to_screen(self, x: f64, y: f64) -> egui::Pos2 {
        let v = self.camera.image_to_view(self.orient.to_frame(self.image, [x, y]), self.view());
        pos2(self.rect.min.x + v[0] as f32, self.rect.min.y + v[1] as f32)
    }

    /// Image point under a screen position.
    pub fn to_image(self, p: egui::Pos2) -> [f64; 2] {
        let v = [(p.x - self.rect.min.x) as f64, (p.y - self.rect.min.y) as f64];
        self.orient.to_image(self.image, self.camera.view_to_image(v, self.view()))
    }

    /// The image rectangle `[x0, y0, x1, y1]` (pixels, clipped to the page) that `r` (screen)
    /// shows, whatever the orientation.
    pub fn image_bbox(self, r: Rect) -> [f64; 4] {
        let pts = [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()].map(|p| self.to_image(p));
        bbox_clipped(&pts, self.image)
    }

    /// The clip-space transform of image points for a GPU pass over `rect`: clip = A p + b,
    /// with A as `[a, b, c, d]` (x' = a x + b y, y' = c x + d y) and b.
    pub fn clip_transform(self) -> ([f32; 4], [f32; 2]) {
        let [vw, vh] = self.view();
        let z = self.camera.zoom;
        let (sx, sy) = (2.0 * z / vw, -2.0 * z / vh);
        let m = self.orient.matrix();
        let f = self.orient.frame_size(self.image);
        let (ci, cf, c) = (self.image, f, self.camera.center);
        // frame(p) = M (p - ci/2) + cf/2; view = z (frame - c) + view/2; clip = view * (2/vw, -2/vh) - (1, -1)
        let t = [cf[0] / 2.0 - (m[0] * ci[0] + m[1] * ci[1]) / 2.0 - c[0], cf[1] / 2.0 - (m[2] * ci[0] + m[3] * ci[1]) / 2.0 - c[1]];
        ([(sx * m[0]) as f32, (sx * m[1]) as f32, (sy * m[2]) as f32, (sy * m[3]) as f32], [(sx * t[0]) as f32, (sy * t[1]) as f32])
    }
}

/// A magnifier under the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loupe {
    /// Magnification over the view.
    pub zoom: f64,
    /// Side of the lens in points.
    pub side: f32,
}

impl Default for Loupe {
    fn default() -> Self {
        Loupe { zoom: 3.0, side: 220.0 }
    }
}

struct Open {
    page: Page,
    info: Arc<PyramidInfo>,
    /// The right-hand side of a split view.
    compare: Option<Arc<PyramidInfo>>,
    camera: Camera,
    /// The orientation the camera's frame is in.
    orient: Orient,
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
    /// Rotation, mirror and flip of the page on screen.
    pub orient: Orient,
    /// Colours inverted (applied to the tiles as they are uploaded).
    invert: bool,
    /// The magnifier, when on.
    pub loupe: Option<Loupe>,
    /// Where the pointer was over the page last frame.
    pub hover: Option<egui::Pos2>,
    /// A pointer position set by a script (`hover`), used instead of the real one.
    pub script_hover: Option<egui::Pos2>,
    /// Whether everything wanted for the current view is drawn.
    settled: bool,
    /// A zoom asked for by a command, applied on the next frame (about the view's centre).
    zoom_request: Option<Zoom>,
    /// Split divider of a compare view, as a fraction of the view width.
    pub split: f32,
    /// A tool (measure, crop, marking a line) takes primary-button drags this frame; panning
    /// stays on the middle or right button.
    pub tool_drag: bool,
    /// Show this part of the page (image fractions) on the next frame.
    region_request: Option<[f64; 4]>,
    /// Where the page was drawn last frame.
    last: Option<Placement>,
}

/// The divider never goes closer to an edge than this fraction of the width.
pub const SPLIT_MIN: f32 = 0.02;

pub fn clamp_split(f: f32) -> f32 {
    if f.is_finite() { f.clamp(SPLIT_MIN, 1.0 - SPLIT_MIN) } else { 0.5 }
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
            orient: Orient::default(),
            invert: false,
            loupe: None,
            hover: None,
            script_hover: None,
            settled: false,
            zoom_request: None,
            split: 0.5,
            tool_drag: false,
            region_request: None,
            last: None,
        }
    }

    /// Show `page`; `neighbours` are the pyramids to keep ready for a quick page turn.
    pub fn open(&mut self, page: Page, info: Arc<PyramidInfo>, neighbours: Vec<Arc<PyramidInfo>>) {
        let camera = Camera::new(self.orient.frame_size([info.width as f64, info.height as f64]));
        self.open = Some(Open { page, info, compare: None, camera, orient: self.orient, fitted: false, last_view: [0.0, 0.0], opened: Instant::now(), first_paint: None, full_view: None });
        self.neighbours = neighbours;
        self.settled = false;
    }

    /// Show the open page through `a` (on the right of the divider: `b`, when comparing). Both
    /// must be the page's size; the view (zoom, position) stays where it is.
    pub fn set_layers(&mut self, a: Arc<PyramidInfo>, b: Option<Arc<PyramidInfo>>) {
        let Some(o) = &mut self.open else { return };
        let fits = |i: &PyramidInfo| (i.width, i.height) == (o.info.width, o.info.height);
        if !fits(&a) || b.as_deref().is_some_and(|b| !fits(b)) {
            return;
        }
        let same = |x: &Arc<PyramidInfo>, y: &Arc<PyramidInfo>| x.key == y.key;
        let unchanged = same(&o.info, &a) && match (&o.compare, &b) {
            (None, None) => true,
            (Some(x), Some(y)) => same(x, y),
            _ => false,
        };
        if !unchanged {
            o.info = a;
            o.compare = b;
            self.settled = false;
        }
    }

    /// Centre the view on part of the page (image fractions `[x, y, w, h]`), zoomed so it fills
    /// most of the view (never zooming out).
    pub fn show_region(&mut self, b: [f64; 4]) {
        self.region_request = Some(b);
    }

    pub fn last_placement(&self) -> Option<Placement> {
        self.last
    }

    /// Invert the colours (or not). The textures are made again from the tile cache.
    pub fn set_invert(&mut self, on: bool) {
        if on != self.invert {
            self.invert = on;
            self.textures.clear();
            self.settled = false;
        }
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
                Ok(mut img) => {
                    if self.invert {
                        for p in img.pixels.iter_mut() {
                            let [r, g, b, a] = p.to_array();
                            *p = Color32::from_rgba_premultiplied(a - r.min(a), a - g.min(a), a - b.min(a), a);
                        }
                    }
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
        let image = [open.info.width as f64, open.info.height as f64];
        // The orientation changed: keep the image point at the centre of the view where it is.
        if open.orient != self.orient {
            let was_fit = (open.camera.zoom - open.camera.fit_zoom(view)).abs() < 1e-9;
            let at = open.orient.to_image(image, open.camera.center);
            open.camera.image = self.orient.frame_size(image);
            open.camera.center = self.orient.to_frame(image, at);
            open.orient = self.orient;
            if was_fit {
                open.fitted = false;
            }
            self.settled = false;
        }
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
        if let Some(b) = self.region_request.take() {
            if open.fitted {
                let pts = [[b[0], b[1]], [b[0] + b[2], b[1]], [b[0], b[1] + b[3]], [b[0] + b[2], b[1] + b[3]]].map(|q| open.orient.to_frame(image, [q[0] * image[0], q[1] * image[1]]));
                let bb = orient::bbox_clipped(&pts, open.camera.image);
                let (w, h) = ((bb[2] - bb[0]).max(1.0), (bb[3] - bb[1]).max(1.0));
                let want = (view[0] / w).min(view[1] / h) * 0.7;
                open.camera.zoom = open.camera.zoom.max(want.min(open.camera.fit_zoom(view) * 6.0));
                open.camera.center = [(bb[0] + bb[2]) / 2.0, (bb[1] + bb[3]) / 2.0];
                open.camera.clamp(view);
            } else {
                self.region_request = Some(b);
            }
        }
        if let Some(z) = self.zoom_request.take() {
            let factor = match z {
                Zoom::By(f) => f,
                Zoom::Actual => 1.0 / (ctx.pixels_per_point() as f64 * open.camera.zoom),
            };
            open.camera.zoom_about(factor, [view[0] / 2.0, view[1] / 2.0], view);
        }
        // Input: drag pans, wheel or pinch zooms about the pointer, double-click zooms in.
        // (A drag with the primary button pans unless a tool takes it; see `pan_with_primary`.)
        if response.dragged_by(egui::PointerButton::Middle) || (response.dragged_by(egui::PointerButton::Primary) && !self.tool_drag) || response.dragged_by(egui::PointerButton::Secondary) {
            let d = response.drag_delta();
            open.camera.pan([d.x as f64, d.y as f64], view);
        }
        self.hover = self.script_hover.or(response.hover_pos());
        if let Some(pointer) = response.hover_pos() {
            let at = [(pointer.x - rect.min.x) as f64, (pointer.y - rect.min.y) as f64];
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll as f64 * 0.0025).exp() * pinch as f64;
            if (factor - 1.0).abs() > 1e-4 {
                open.camera.zoom_about(factor, at, view);
            }
            if response.double_clicked() && !self.tool_drag {
                open.camera.zoom_about(2.0, at, view);
            }
        }
        open.camera.clamp(view);
        let placement = Placement { rect, camera: open.camera, orient: self.orient, image };
        self.last = Some(placement);

        // Which tiles: the target level for the view, every coarser level under it; in a split
        // view, each side only for its part of the view.
        let ppp = ui.ctx().pixels_per_point() as f64;
        let target = pick_scale(&open.info.scale_factors, open.camera.image_px_per_screen_px(ppp));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, crate::theme::palette(ui).canvas.color());
        let divider = rect.min.x + clamp_split(self.split) * rect.width();
        let sides: Vec<(Arc<PyramidInfo>, Rect)> = match &open.compare {
            None => vec![(open.info.clone(), rect)],
            Some(b) => vec![
                (open.info.clone(), Rect::from_min_max(rect.min, pos2(divider, rect.max.y))),
                (b.clone(), Rect::from_min_max(pos2(divider, rect.min.y), rect.max)),
            ],
        };
        let mut wanted: Vec<Request> = Vec::new();
        let mut target_missing = 0;
        let mut drew_any = false;
        let centre = open.orient.to_image(image, open.camera.center);
        for (info, clip) in &sides {
            // the part of the image this side shows
            let vis = placement.image_bbox(*clip);
            let pass = draw_pyramid(&mut self.textures, info, &placement, &painter.with_clip_rect(*clip), vis, target, centre);
            wanted.extend(pass.wanted);
            target_missing += pass.target_missing;
            drew_any |= pass.drew_any;
        }
        // The magnifier: the same layer at a higher zoom in a lens beside the pointer.
        if let (Some(loupe), Some(at)) = (self.loupe, self.hover.filter(|p| rect.contains(*p))) {
            let lens = loupe_rect(rect, at, loupe.side);
            let mut cam = open.camera;
            cam.center = open.camera.view_to_image([(at.x - rect.min.x) as f64, (at.y - rect.min.y) as f64], view);
            cam.zoom = open.camera.zoom * loupe.zoom;
            let lp = Placement { rect: lens, camera: cam, orient: self.orient, image };
            let p = crate::theme::palette(ui);
            let lpainter = ui.painter_at(lens);
            lpainter.rect_filled(lens, 0.0, p.canvas.color());
            let info = open.info.clone();
            let lt = pick_scale(&info.scale_factors, cam.image_px_per_screen_px(ppp));
            let vis = lp.image_bbox(lens);
            let pass = draw_pyramid(&mut self.textures, &info, &lp, &lpainter, vis, lt, lp.to_image(lens.center()));
            // the lens wants its tiles after the view's
            wanted.extend(pass.wanted);
            let c = lens.center();
            let s = egui::Stroke::new(1.25, p.accent.color());
            lpainter.line_segment([c - egui::vec2(18.0, 0.0), c + egui::vec2(18.0, 0.0)], s);
            lpainter.line_segment([c - egui::vec2(0.0, 18.0), c + egui::vec2(0.0, 18.0)], s);
            ui.painter().rect_stroke(lens, egui::CornerRadius::same(8), egui::Stroke::new(2.0, p.accent.color()), egui::StrokeKind::Outside);
            let q = placement.to_image(at);
            let badge = format!("{}×  ·  {:.0}%, {:.0}%", loupe.zoom, 100.0 * q[0] / image[0], 100.0 * q[1] / image[1]);
            let font = egui::FontId::proportional(crate::theme::tokens().typ.caption.size);
            let g = ui.painter().layout_no_wrap(badge, font, p.text.color());
            let br = Rect::from_min_size(lens.left_bottom() + egui::vec2(0.0, 4.0), g.size() + egui::vec2(12.0, 6.0));
            ui.painter().rect_filled(br, egui::CornerRadius::same(6), p.overlay.color());
            ui.painter().galley(br.min + egui::vec2(6.0, 3.0), g, p.text.color());
        }
        if open.compare.is_some() {
            let p = crate::theme::palette(ui);
            painter.line_segment([pos2(divider, rect.min.y), pos2(divider, rect.max.y)], egui::Stroke::new(2.0, p.overlay.color()));
            painter.line_segment([pos2(divider, rect.min.y), pos2(divider, rect.max.y)], egui::Stroke::new(1.0, p.text.color()));
            let knob = Rect::from_center_size(pos2(divider, rect.center().y), egui::vec2(14.0, 44.0));
            painter.rect_filled(knob, egui::CornerRadius::same(7), p.overlay.color());
            painter.rect_stroke(knob, egui::CornerRadius::same(7), egui::Stroke::new(1.0, p.text.color()), egui::StrokeKind::Inside);
            let handle = ui.interact(Rect::from_center_size(pos2(divider, rect.center().y), egui::vec2(16.0, rect.height())), ui.id().with("split-divider"), Sense::drag());
            let handle = handle.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            handle.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Slider, true, "Split divider"));
            if handle.dragged() {
                if let Some(at) = handle.interact_pointer_pos() {
                    self.split = clamp_split((at.x - rect.min.x) / rect.width().max(1.0));
                    ctx.request_repaint();
                }
            }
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

/// What drawing one pyramid found: tiles still wanted (most wanted first), target-level tiles
/// missing, whether anything was drawn.
struct Pass {
    wanted: Vec<Request>,
    target_missing: usize,
    drew_any: bool,
}

/// Draw the tiles of `info` that cover `vis` (image coordinates) with the textures there are,
/// coarse levels first, and list the missing ones (coarse first, then the target level from the
/// centre out).
fn draw_pyramid(textures: &mut TextureLru, info: &Arc<PyramidInfo>, placement: &Placement, painter: &egui::Painter, vis: [f64; 4], target: u32, center: [f64; 2]) -> Pass {
    let mut out = Pass { wanted: Vec::new(), target_missing: 0, drew_any: false };
    if vis[2] <= vis[0] || vis[3] <= vis[1] {
        return out;
    }
    let pyramid = Arc::new(info.key.clone());
    // the target level of this pyramid (the same scale factors for every layer of a page)
    let target = info.scale_factors.iter().copied().filter(|&s| s <= target).max().unwrap_or(1);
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
                match textures.get(&id) {
                    Some(tex) => {
                        let corners = [placement.to_screen(x0, y0), placement.to_screen(x1, y0), placement.to_screen(x1, y1), placement.to_screen(x0, y1)];
                        painter.add(quad(tex, corners));
                        out.drew_any = true;
                    }
                    None => {
                        if scale == target {
                            out.target_missing += 1;
                        }
                        let (cx, cy) = ((x0 + x1) / 2.0 - center[0], (y0 + y1) / 2.0 - center[1]);
                        level.push((cx * cx + cy * cy, Request { id, info: info.clone() }));
                    }
                }
            }
        }
        level.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.wanted.extend(level.into_iter().map(|(_, r)| r));
    }
    out
}

/// A textured quad with the tile's corners at `c` (top left, top right, bottom right, bottom left
/// of the tile), so any rotation, mirror or flip draws it in place.
fn quad(tex: egui::TextureId, c: [egui::Pos2; 4]) -> egui::Shape {
    let mut m = egui::Mesh::with_texture(tex);
    let uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    for i in 0..4 {
        m.vertices.push(egui::epaint::Vertex { pos: c[i], uv: uv[i], color: Color32::WHITE });
    }
    m.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    egui::Shape::mesh(m)
}

/// Where the magnifier sits: up and to the right of the pointer, kept inside the view.
pub fn loupe_rect(view: Rect, at: egui::Pos2, side: f32) -> Rect {
    let side = side.min(view.width() * 0.45).min(view.height() * 0.45).max(40.0);
    let gap = 24.0;
    let mut min = at + egui::vec2(gap, -gap - side);
    if min.x + side > view.max.x {
        min.x = at.x - gap - side;
    }
    if min.y < view.min.y {
        min.y = at.y + gap;
    }
    min.x = min.x.clamp(view.min.x, (view.max.x - side).max(view.min.x));
    min.y = min.y.clamp(view.min.y, (view.max.y - side).max(view.min.y));
    Rect::from_min_size(min, egui::vec2(side, side))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_round_trips_in_every_orientation_and_matches_the_gpu_transform() {
        let image = [800.0, 600.0];
        let rect = Rect::from_min_size(pos2(10.0, 20.0), egui::vec2(500.0, 400.0));
        for rotation in [0.0, 90.0, 180.0, -90.0, 20.0] {
            for (mirror, flip_v) in [(false, false), (true, false), (false, true)] {
                let orient = Orient { rotation, mirror, flip_v };
                let mut camera = Camera::new(orient.frame_size(image));
                camera.fit([500.0, 400.0]);
                camera.zoom_about(1.7, [120.0, 80.0], [500.0, 400.0]);
                let pl = Placement { rect, camera, orient, image };
                let (a, b) = pl.clip_transform();
                for p in [[0.0, 0.0], [800.0, 600.0], [123.0, 456.0]] {
                    let s = pl.to_screen(p[0], p[1]);
                    let q = pl.to_image(s);
                    assert!((q[0] - p[0]).abs() < 1e-3 && (q[1] - p[1]).abs() < 1e-3, "{orient:?}");
                    // the GPU transform lands on the same screen point
                    let (x, y) = (p[0] as f32, p[1] as f32);
                    let clip = [a[0] * x + a[1] * y + b[0], a[2] * x + a[3] * y + b[1]];
                    let sx = rect.min.x + (clip[0] + 1.0) / 2.0 * rect.width();
                    let sy = rect.min.y + (1.0 - clip[1]) / 2.0 * rect.height();
                    assert!((sx - s.x).abs() < 0.05 && (sy - s.y).abs() < 0.05, "{orient:?} {p:?}: {sx},{sy} vs {s:?}");
                }
                let bb = pl.image_bbox(rect);
                assert!(bb[0] >= 0.0 && bb[2] <= 800.0 && bb[2] > bb[0]);
            }
        }
    }

    #[test]
    fn the_loupe_stays_in_the_view() {
        let view = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(1000.0, 800.0));
        for at in [pos2(5.0, 5.0), pos2(995.0, 5.0), pos2(500.0, 400.0), pos2(995.0, 795.0)] {
            let r = loupe_rect(view, at, 220.0);
            assert!(view.contains_rect(r), "{at:?} {r:?}");
            assert!(!r.contains(at), "the lens never covers the pointer");
        }
    }

    #[test]
    fn split_is_clamped() {
        assert_eq!(super::clamp_split(0.5), 0.5);
        assert_eq!(super::clamp_split(-3.0), super::SPLIT_MIN);
        assert_eq!(super::clamp_split(7.0), 1.0 - super::SPLIT_MIN);
        assert_eq!(super::clamp_split(f32::NAN), 0.5);
    }
}

//! Overlay layers of the current page: which exist, which are switched on, loading them off the
//! UI thread (shared WSOV cache, then three levels of detail and a hit grid), uploading them to
//! the GPU, drawing them with the page transform, and the tapped item's card.
pub mod gpu;

use crate::viewer::Placement;
use eframe::egui_wgpu;
use gpu::{DrawLayer, LayerKey, OverlayCallback, OverlayGpu};
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ws_overlay::mesh::{build_mesh, lod_for, HitGrid, Mesh, LOD_TOLERANCE};
use ws_overlay::{parse_css_colour, LayerParts, OverlayCache, OverlayGeom};
use ws_store::Store;

const DEFAULT_COLOUR: [u8; 4] = [0xe8, 0xb0, 0x4b, 255];
/// Strokes are never thinner than this on screen (physical pixels).
const MIN_STROKE_PX: f64 = 1.2;

struct Built {
    key: LayerKey,
    result: Result<(OverlayGeom, Vec<Mesh>, HitGrid), String>,
    took: Duration,
}

struct Ready {
    geom: Arc<OverlayGeom>,
    grid: HitGrid,
    colors: Vec<[f32; 4]>,
    uploaded: bool,
    /// From the request to the first frame it was drawn in.
    requested: Instant,
    visible_after: Option<Duration>,
    build: Duration,
}

/// The tapped item.
pub struct Selection {
    pub layer: String,
    pub item: usize,
    pub id: String,
    pub class: String,
    pub info: Vec<(String, String)>,
}

pub struct Overlays {
    store: Store,
    cache: OverlayCache,
    page: Option<(String, String)>,
    pub layers: Vec<LayerParts>,
    /// Layer name -> on, opacity (kept across pages).
    pub prefs: BTreeMap<String, (bool, f32)>,
    ready: HashMap<LayerKey, Ready>,
    loading: HashMap<LayerKey, Instant>,
    tx: Sender<Built>,
    rx: Receiver<Built>,
    pub selection: Option<Selection>,
    pub last_error: Option<String>,
}

impl Overlays {
    pub fn new(store: Store, cache: OverlayCache, on: &[String]) -> Overlays {
        let (tx, rx) = channel();
        let prefs = on.iter().map(|l| (l.clone(), (true, 0.85))).collect();
        Overlays { store, cache, page: None, layers: Vec::new(), prefs, ready: HashMap::new(), loading: HashMap::new(), tx, rx, selection: None, last_error: None }
    }

    /// A new page: list its layers (bodies are not read) and forget the old page's GPU data.
    pub fn set_page(&mut self, rs: Option<&egui_wgpu::RenderState>, manuscript: &str, page: &str) {
        let id = (manuscript.to_string(), page.to_string());
        if self.page.as_ref() == Some(&id) {
            return;
        }
        self.layers = OverlayCache::page_layers(&self.store, manuscript, page).unwrap_or_default();
        self.ready.retain(|k, _| k.0 == id.0 && k.1 == id.1);
        if let Some(rs) = rs {
            OverlayGpu::retain(rs, |k| k.0 == id.0 && k.1 == id.1);
        }
        self.selection = None;
        self.page = Some(id);
    }

    fn key(&self, layer: &str) -> Option<LayerKey> {
        self.page.as_ref().map(|(m, p)| (m.clone(), p.clone(), layer.to_string()))
    }

    pub fn is_on(&self, layer: &str) -> bool {
        self.prefs.get(layer).is_some_and(|p| p.0)
    }

    /// Everything switched on is drawn (or failed).
    pub fn settled(&self) -> bool {
        self.layers.iter().filter(|l| self.is_on(&l.layer)).all(|l| self.key(&l.layer).is_some_and(|k| self.ready.get(&k).is_some_and(|r| r.visible_after.is_some())))
            || self.last_error.is_some()
    }

    /// (layer, items, points, build ms, visible ms) of the loaded layers.
    pub fn timings(&self) -> Vec<(String, usize, usize, f64, Option<f64>)> {
        self.ready.iter().map(|(k, r)| (k.2.clone(), r.geom.n_items(), r.geom.n_points(), r.build.as_secs_f64() * 1e3, r.visible_after.map(|d| d.as_secs_f64() * 1e3))).collect()
    }

    fn request(&mut self, key: LayerKey) {
        if self.ready.contains_key(&key) || self.loading.contains_key(&key) {
            return;
        }
        self.loading.insert(key.clone(), Instant::now());
        let (store, cache, tx) = (self.store.clone(), self.cache.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let t = Instant::now();
            let result = match cache.geometry(&store, &key.0, &key.1, &key.2) {
                Ok(Some((_, g))) => {
                    let meshes = LOD_TOLERANCE.iter().map(|&tol| build_mesh(&g, tol)).collect();
                    let grid = HitGrid::build(&g);
                    Ok((g, meshes, grid))
                }
                Ok(None) => Err(format!("{}: no such layer", key.2)),
                Err(e) => Err(format!("{}: {e}", key.2)),
            };
            let _ = tx.send(Built { key, result, took: t.elapsed() });
        });
    }

    fn receive(&mut self, ctx: &egui::Context, rs: Option<&egui_wgpu::RenderState>) {
        while let Ok(b) = self.rx.try_recv() {
            let requested = self.loading.remove(&b.key).unwrap_or_else(Instant::now);
            if self.page.as_ref().is_none_or(|(m, p)| *m != b.key.0 || *p != b.key.1) {
                continue; // the page changed meanwhile
            }
            match b.result {
                Ok((geom, meshes, grid)) => {
                    let colors = geom
                        .meta
                        .classes
                        .iter()
                        .map(|c| {
                            let rgba = geom.meta.styles.get(c).and_then(|s| parse_css_colour(s)).unwrap_or(DEFAULT_COLOUR);
                            [rgba[0] as f32 / 255.0, rgba[1] as f32 / 255.0, rgba[2] as f32 / 255.0, rgba[3] as f32 / 255.0]
                        })
                        .collect();
                    let mut uploaded = false;
                    if let Some(rs) = rs {
                        OverlayGpu::upload(rs, b.key.clone(), &meshes);
                        uploaded = true;
                    }
                    self.ready.insert(b.key, Ready { geom: Arc::new(geom), grid, colors, uploaded, requested, visible_after: None, build: b.took });
                }
                Err(e) => self.last_error = Some(e),
            }
            ctx.request_repaint();
        }
    }

    /// Queue the layers that are on, take finished ones, and draw them over the page.
    pub fn draw(&mut self, ui: &mut egui::Ui, rs: Option<&egui_wgpu::RenderState>, placement: &Placement) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx, rs);
        let wanted: Vec<LayerKey> = self.layers.iter().filter(|l| self.is_on(&l.layer)).filter_map(|l| self.key(&l.layer)).collect();
        for k in &wanted {
            self.request(k.clone());
        }
        if !self.loading.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        let rect = placement.rect;
        let cam = placement.camera;
        let (vw, vh) = (rect.width() as f64, rect.height() as f64);
        let ppp = ctx.pixels_per_point() as f64;
        let ipp = cam.image_px_per_screen_px(ppp);
        let vis = cam.visible([vw, vh]);
        let view = if placement.mirror {
            [(cam.image[0] - vis[2]) as f32, vis[1] as f32, (cam.image[0] - vis[0]) as f32, vis[3] as f32]
        } else {
            [vis[0] as f32, vis[1] as f32, vis[2] as f32, vis[3] as f32]
        };
        // clip = image * scale + offset (see the shader); the mirror flips x about the page.
        let sx = cam.zoom * 2.0 / vw;
        let sy = -cam.zoom * 2.0 / vh;
        let (scale, offset) = if placement.mirror {
            ([-sx as f32, sy as f32], [((cam.image[0] - cam.center[0]) * sx) as f32, (-cam.center[1] * sy) as f32])
        } else {
            ([sx as f32, sy as f32], [(-cam.center[0] * sx) as f32, (-cam.center[1] * sy) as f32])
        };
        let mut layers = Vec::new();
        for k in wanted {
            let Some(r) = self.ready.get_mut(&k) else { continue };
            if !r.uploaded {
                continue;
            }
            if r.visible_after.is_none() {
                r.visible_after = Some(r.requested.elapsed());
            }
            let opacity = self.prefs.get(&k.2).map_or(0.85, |p| p.1);
            layers.push(DrawLayer { key: k, lod: lod_for(ipp), view, scale, offset, min_half: (MIN_STROKE_PX * ipp / 2.0) as f32, opacity, colors: r.colors.clone() });
        }
        if !layers.is_empty() {
            ui.painter().with_clip_rect(rect).add(egui_wgpu::Callback::new_paint_callback(rect, OverlayCallback { layers }));
        }
        // The tapped item: a white halo drawn by egui over the GPU strokes.
        if let Some(sel) = &self.selection {
            if let Some(r) = self.key(&sel.layer).and_then(|k| self.ready.get(&k)) {
                let pts: Vec<egui::Pos2> = r.geom.item_points(sel.item).map(|(x, y, _)| placement.to_screen(x as f64, y as f64)).collect();
                ui.painter().with_clip_rect(rect).add(egui::Shape::line(pts, egui::Stroke::new(3.0, egui::Color32::from_white_alpha(220))));
            }
        }
    }

    /// Select the item under a click (layers on top first). Returns whether anything was hit.
    pub fn click(&mut self, placement: &Placement, at: egui::Pos2, ppp: f32) -> bool {
        let [x, y] = placement.to_image(at);
        let tol = (6.0 / (placement.camera.zoom * ppp as f64)) as f32;
        self.selection = None;
        for l in self.layers.iter().rev().filter(|l| self.is_on(&l.layer)) {
            let Some(k) = self.key(&l.layer) else { continue };
            let Some(r) = self.ready.get(&k) else { continue };
            if let Some(i) = r.grid.hit(&r.geom, x as f32, y as f32, tol) {
                let extra = r.geom.extra().unwrap_or_default();
                let info = extra.info.get(i).cloned().flatten().unwrap_or_default().into_iter().map(|(k, v)| (k, info_text(&v))).collect();
                let class = r.geom.meta.classes.get(r.geom.item_class[i] as usize).cloned().unwrap_or_default();
                self.selection = Some(Selection { layer: l.layer.clone(), item: i, id: extra.ids.get(i).cloned().unwrap_or_default(), class, info });
                return true;
            }
        }
        false
    }

    /// The side panel: switches, opacity, legend, the tapped item.
    pub fn panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("Layers");
        if self.layers.is_empty() {
            ui.weak("No overlay layers on this page.");
        }
        let layers = self.layers.clone();
        for l in &layers {
            ui.push_id(&l.layer, |ui| {
                let key = self.key(&l.layer);
                let r = key.as_ref().and_then(|k| self.ready.get(k));
                let pref = self.prefs.entry(l.layer.clone()).or_insert((false, 0.85));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut pref.0, &l.layer);
                    if let Some(r) = r {
                        ui.weak(format!("{} items", r.geom.n_items()));
                    } else if key.as_ref().is_some_and(|k| self.loading.contains_key(k)) {
                        ui.spinner();
                    }
                });
                if pref.0 {
                    ui.add(egui::Slider::new(&mut pref.1, 0.05..=1.0).text("opacity"));
                    if let Some(r) = r {
                        ui.horizontal_wrapped(|ui| {
                            for (c, col) in r.geom.meta.classes.iter().zip(&r.colors) {
                                let colour = egui::Color32::from_rgb((col[0] * 255.0) as u8, (col[1] * 255.0) as u8, (col[2] * 255.0) as u8);
                                ui.colored_label(colour, format!("■ {c}"));
                            }
                        });
                        if !r.geom.meta.legend.is_empty() {
                            egui::CollapsingHeader::new("legend").id_salt(("legend", &l.layer)).show(ui, |ui| ui.label(&r.geom.meta.legend));
                        }
                    }
                }
            });
        }
        if let Some(e) = &self.last_error {
            ui.colored_label(egui::Color32::from_rgb(230, 120, 90), e);
        }
        if let Some(s) = &self.selection {
            ui.separator();
            ui.strong(format!("{} · {}", s.layer, s.id));
            ui.label(format!("class {}", s.class));
            egui::Grid::new("item-info").striped(true).show(ui, |ui| {
                for (k, v) in &s.info {
                    ui.label(k);
                    ui.label(v);
                    ui.end_row();
                }
            });
        }
    }

    /// Switch every layer of the page on or off.
    pub fn toggle_all(&mut self) {
        let any_on = self.layers.iter().any(|l| self.is_on(&l.layer));
        for l in &self.layers {
            self.prefs.entry(l.layer.clone()).or_insert((false, 0.85)).0 = !any_on;
        }
    }
}

fn info_text(v: &ws_core::InfoValue) -> String {
    match v {
        ws_core::InfoValue::Text(s) => s.clone(),
        ws_core::InfoValue::Num(n) => format!("{n}"),
        ws_core::InfoValue::Flag(b) => b.to_string(),
    }
}

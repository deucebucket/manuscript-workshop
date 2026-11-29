//! The items shelf: parts of pages saved with "Crop item" (here or in the browser UI), with
//! their thumbnails. Clicking one opens its page and shows the part.
use crate::app::NativeApp;
use crate::theme::{palette, tokens};
use egui::RichText;
use egui_phosphor::regular as ic;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct Item {
    pub key: String,
    pub title: String,
    pub page: String,
    pub bx: [f64; 4],
    pub thumbnail: Option<String>,
}

pub fn read_items(store: &ws_store::Store, m: &str) -> Result<Vec<Item>, String> {
    let recs = store.list_records(crate::crop::COLLECTION_ITEM, m, None).map_err(|e| e.to_string())?;
    let mut v: Vec<(i64, Item)> = recs
        .into_iter()
        .filter_map(|r| {
            let b = &r.body;
            let f = |k: &str| b["box"][k].as_f64();
            Some((r.ts_ms, Item { key: r.key.clone(), title: b["title"].as_str().unwrap_or("Item").to_string(), page: b["page"].as_str()?.to_string(), bx: [f("x")?, f("y")?, f("w")?, f("h")?], thumbnail: b["thumbnail"].as_str().map(str::to_string) }))
        })
        .collect();
    v.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    Ok(v.into_iter().map(|(_, i)| i).collect())
}

/// A data URL thumbnail decoded.
pub fn decode_thumb(url: &str) -> Option<egui::ColorImage> {
    use base64::Engine;
    let b64 = url.split_once(";base64,")?.1;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    crate::viewer::loader::decode(&bytes).ok()
}

#[derive(Default)]
pub struct Shelf {
    pub items: Option<(String, Result<Vec<Item>, String>)>,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
}

impl Shelf {
    pub fn refresh(&mut self) {
        self.items = None;
    }
}

impl NativeApp {
    pub(crate) fn items_panel(&mut self, ui: &mut egui::Ui) {
        let Some(m) = self.manuscripts.get(self.ms).map(|m| m.slug.clone()) else {
            crate::widgets::empty_state(ui, ic::BOOKMARKS_SIMPLE, "No manuscript", "Add a manuscript first.");
            return;
        };
        if self.shelf.items.as_ref().is_none_or(|(x, _)| *x != m) {
            self.shelf.items = Some((m.clone(), read_items(&self.store, &m)));
        }
        let items = match &self.shelf.items {
            Some((_, Ok(v))) => v.clone(),
            Some((_, Err(e))) => {
                crate::widgets::error_state(ui, "Could not read the shelf", e);
                return;
            }
            None => return,
        };
        if items.is_empty() {
            crate::widgets::empty_state(ui, ic::CROP, "The shelf is empty", "Use Crop item on the view toolbar and drag a box over the page to save that part here.");
            return;
        }
        let t = tokens();
        let p = palette(ui);
        let mut open: Option<(String, [f64; 4])> = None;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for it in &items {
                ui.horizontal(|ui| {
                    let tex = self.shelf.thumbs.entry(it.key.clone()).or_insert_with(|| it.thumbnail.as_deref().and_then(decode_thumb).map(|img| ui.ctx().load_texture(format!("item-{}", it.key), img, egui::TextureOptions::LINEAR)));
                    match tex {
                        Some(tex) => {
                            let s = tex.size_vec2();
                            let k = 72.0 / s.x.max(s.y).max(1.0);
                            ui.image((tex.id(), s * k));
                        }
                        None => {
                            ui.label(RichText::new(ic::IMAGE).size(40.0).color(p.text_muted.color()));
                        }
                    }
                    ui.vertical(|ui| {
                        if ui.link(RichText::new(&it.title).strong()).on_hover_text("Open the page at this item").clicked() {
                            open = Some((it.page.clone(), it.bx));
                        }
                        ui.label(RichText::new(format!("page {}", it.page)).size(t.typ.caption.size).color(p.text_muted.color()));
                    });
                });
                ui.separator();
            }
        });
        if let Some((pg, bx)) = open {
            if let Some(i) = self.pages.iter().position(|x| x.page == pg) {
                if self.current != Some(i) {
                    self.open_page(i);
                }
                self.viewer.show_region(bx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_items_newest_first_and_decodes_thumbnails() {
        let dir = tempfile::tempdir().unwrap();
        let store = ws_store::Store::open(&dir.path().join("w.db")).unwrap();
        let who: ws_core::Author = "x".parse().unwrap();
        let thumb = crate::crop::data_url(&image::RgbImage::new(8, 4)).unwrap();
        for (k, t) in [("a", None), ("b", Some(thumb))] {
            let mut body = serde_json::json!({"title": k, "page": "p1", "box": {"x": 0.1, "y": 0.1, "w": 0.2, "h": 0.2}});
            if let Some(t) = t {
                body["thumbnail"] = serde_json::json!(t);
            }
            store.put_record(&ws_store::RecordWrite { collection: "item", manuscript: "m", key: k, page: Some("p1"), body }, &who).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        let v = super::read_items(&store, "m").unwrap();
        assert_eq!(v.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        let img = super::decode_thumb(v[0].thumbnail.as_deref().unwrap()).unwrap();
        assert_eq!(img.size, [8, 4]);
    }
}

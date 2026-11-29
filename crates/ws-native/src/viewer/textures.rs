//! GPU textures of decoded tiles, bounded by a byte budget, least recently drawn dropped first.
//! Dropping a `TextureHandle` frees its GPU texture.
use super::loader::TileId;
use std::collections::HashMap;

pub struct TextureLru {
    map: HashMap<TileId, (egui::TextureHandle, u64, usize)>,
    bytes: usize,
    budget: usize,
    frame: u64,
}

impl TextureLru {
    pub fn new(budget: usize) -> TextureLru {
        TextureLru { map: HashMap::new(), bytes: 0, budget, frame: 0 }
    }

    /// Start a frame: tiles touched from now on count as in use.
    pub fn next_frame(&mut self) {
        self.frame += 1;
    }

    pub fn get(&mut self, id: &TileId) -> Option<egui::TextureId> {
        let frame = self.frame;
        self.map.get_mut(id).map(|(t, used, _)| {
            *used = frame;
            t.id()
        })
    }

    pub fn contains(&self, id: &TileId) -> bool {
        self.map.contains_key(id)
    }

    pub fn insert(&mut self, id: TileId, tex: egui::TextureHandle) {
        let [w, h] = tex.size();
        let size = w * h * 4;
        if let Some((_, _, old)) = self.map.insert(id, (tex, self.frame, size)) {
            self.bytes -= old;
        }
        self.bytes += size;
        self.evict();
    }

    fn evict(&mut self) {
        if self.bytes <= self.budget {
            return;
        }
        let mut by_age: Vec<(u64, TileId)> = self.map.iter().filter(|(_, (_, used, _))| *used < self.frame).map(|(k, (_, used, _))| (*used, k.clone())).collect();
        by_age.sort_by_key(|(u, _)| *u);
        for (_, k) in by_age {
            if self.bytes <= self.budget * 9 / 10 {
                break;
            }
            if let Some((_, _, size)) = self.map.remove(&k) {
                self.bytes -= size;
            }
        }
    }

    /// Drop every texture (the pixels changed, e.g. inverted colours).
    pub fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
}

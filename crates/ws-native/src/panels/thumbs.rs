//! Page thumbnails for the Library: the coarsest tile of each page, read and shrunk on one
//! worker thread, only for rows on screen, kept in a small texture cache.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use ws_core::Page;
use ws_tiles::TileCache;

/// Thumbnails kept (oldest dropped first).
const KEEP: usize = 256;
/// Longest side of a thumbnail, in pixels.
pub const SIDE: u32 = 96;

type Key = (String, String);

pub struct Thumbs {
    tx: Sender<Page>,
    rx: Receiver<(Key, Option<egui::ColorImage>)>,
    textures: HashMap<Key, Option<egui::TextureHandle>>,
    order: VecDeque<Key>,
    asked: HashSet<Key>,
}

/// The smallest image of a page's pyramid, shrunk to [`SIDE`]. `None` when the page has no
/// tiles yet (they are being built) or the tile cannot be read.
fn make(cache: &TileCache, page: &Page) -> Option<egui::ColorImage> {
    let info = cache.original(page).ok()?;
    let scale = *info.scale_factors.iter().max()?;
    if info.grid(scale) != (1, 1) {
        return None;
    }
    let bytes = cache.tile(&info, scale, 0, 0).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.thumbnail(SIDE, SIDE).to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()))
}

impl Thumbs {
    pub fn new(cache: TileCache, ctx: &egui::Context) -> Thumbs {
        let (tx, jobs) = channel::<Page>();
        let (done, rx) = channel();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("ws-native-thumbs".into()).spawn(move || {
            while let Ok(page) = jobs.recv() {
                let img = make(&cache, &page);
                if done.send(((page.manuscript.clone(), page.page.clone()), img)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Thumbs { tx, rx, textures: HashMap::new(), order: VecDeque::new(), asked: HashSet::new() }
    }

    /// The thumbnail of a page: `Some(None)` means none can be made, `None` means not yet.
    pub fn get(&mut self, ctx: &egui::Context, page: &Page) -> Option<Option<egui::TextureHandle>> {
        while let Ok((key, img)) = self.rx.try_recv() {
            let tex = img.map(|i| ctx.load_texture(format!("thumb-{}-{}", key.0, key.1), i, egui::TextureOptions::LINEAR));
            self.asked.remove(&key);
            self.order.push_back(key.clone());
            self.textures.insert(key, tex);
            while self.order.len() > KEEP {
                if let Some(old) = self.order.pop_front() {
                    self.textures.remove(&old);
                }
            }
        }
        let key = (page.manuscript.clone(), page.page.clone());
        if let Some(t) = self.textures.get(&key) {
            return Some(t.clone());
        }
        if self.asked.insert(key) {
            let _ = self.tx.send(page.clone());
        }
        None
    }

    /// Forget the thumbnails that were not available (tiles may exist now).
    pub fn retry_missing(&mut self) {
        self.textures.retain(|_, t| t.is_some());
    }
}

//! Tile loading off the UI thread: worker threads take the most wanted tile, read its bytes from
//! the shared tile cache, decode the JPEG to RGBA and hand it back. The UI thread replaces the
//! wanted list every frame (so tiles that left the view are never decoded) and uploads finished
//! images to the GPU a few at a time.
use std::collections::{HashSet, VecDeque};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use ws_tiles::{PyramidInfo, PyramidKey, TileCache};

/// One tile of one pyramid.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TileId {
    pub pyramid: Arc<PyramidKey>,
    pub scale: u32,
    pub col: u32,
    pub row: u32,
}

pub struct Request {
    pub id: TileId,
    pub info: Arc<PyramidInfo>,
}

pub struct Decoded {
    pub id: TileId,
    pub image: Result<egui::ColorImage, String>,
}

struct Shared {
    queue: Mutex<(VecDeque<Request>, HashSet<TileId>)>,
    cv: Condvar,
}

pub struct Loader {
    shared: Arc<Shared>,
    rx: Receiver<Decoded>,
}

impl Loader {
    /// `threads` decode workers; `wake` is called when a tile is ready (to request a repaint).
    pub fn new(cache: TileCache, threads: usize, wake: impl Fn() + Send + Sync + 'static) -> Loader {
        let shared = Arc::new(Shared { queue: Mutex::new((VecDeque::new(), HashSet::new())), cv: Condvar::new() });
        let (tx, rx) = channel();
        let wake = Arc::new(wake);
        for n in 0..threads.max(1) {
            let (shared, tx, cache, wake) = (shared.clone(), tx.clone(), cache.clone(), wake.clone());
            std::thread::Builder::new().name(format!("ws-native-decode-{n}")).spawn(move || worker(shared, tx, cache, move || wake())).expect("decode thread");
        }
        Loader { shared, rx }
    }

    /// Replace what is waiting with `wanted` (most wanted first). Tiles being decoded right now
    /// are not affected and are not asked for twice.
    pub fn set_wanted(&self, wanted: Vec<Request>) {
        let mut q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        let busy = &q.1;
        let fresh: VecDeque<Request> = wanted.into_iter().filter(|r| !busy.contains(&r.id)).collect();
        q.0 = fresh;
        self.shared.cv.notify_all();
    }

    /// Tiles waiting, being decoded, or decoded and not yet taken.
    pub fn pending(&self) -> usize {
        let q = self.shared.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.0.len() + q.1.len()
    }

    pub fn try_recv(&self) -> Option<Decoded> {
        let d = self.rx.try_recv().ok()?;
        // Only now can it be asked for again: a decoded tile waiting in the channel is never
        // decoded a second time, so the backlog is bounded by what is wanted.
        self.shared.queue.lock().unwrap_or_else(|e| e.into_inner()).1.remove(&d.id);
        Some(d)
    }
}

fn worker(shared: Arc<Shared>, tx: Sender<Decoded>, cache: TileCache, wake: impl Fn()) {
    loop {
        let req = {
            let mut q = shared.queue.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(r) = q.0.pop_front() {
                    q.1.insert(r.id.clone());
                    break r;
                }
                q = shared.cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let image = cache
            .tile(&req.info, req.id.scale, req.id.col, req.id.row)
            .map_err(|e| e.to_string())
            .and_then(|bytes| decode(&bytes));
        if tx.send(Decoded { id: req.id, image }).is_err() {
            return; // the viewer is gone
        }
        wake();
    }
}

/// JPEG (or any supported image) bytes to an egui image.
pub fn decode(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

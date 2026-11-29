//! Static IIIF Image API 2.1 level-0 tile pyramid.
//!
//! The files written are exactly the URLs OpenSeadragon's `IIIFTileSource`
//! builds from the `info.json` (`getTileUrl` in OpenSeadragon 6.1.1), because
//! a static directory cannot answer any other request:
//!
//! ```text
//! out_dir/info.json
//! out_dir/{x},{y},{w},{h}/{sw},/0/default.jpg
//! ```
//!
//! with OpenSeadragon's two keyword substitutions: the region is `full` when
//! it covers the whole image, and the size is `full` when `sw` equals the
//! image width.
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, RgbImage};
use rayon::prelude::*;
use serde_json::json;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum TileError {
    #[error("{0}")]
    Invalid(String),
    #[error("{}: {width}×{height} is over the import limit of {MAX_PIXELS} pixels, {MAX_SIDE} per side", path.display())]
    Oversize { path: PathBuf, width: u32, height: u32 },
    #[error("{}: {source}", path.display())]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{}: {source}", path.display())]
    Image { path: PathBuf, source: image::ImageError },
}
pub type Result<T> = std::result::Result<T, TileError>;

pub const DEFAULT_TILE: u32 = 512;
pub const JPEG_QUALITY: u8 = 88;
/// Largest image accepted, checked from the file header before decoding.
/// The largest known real page is about 58 megapixels. A build peaks at
/// about 12 bytes per source pixel (3 for the RGB source, 6 for the `f32`
/// buffer `imageops::resize` uses while halving it, the rest levels and
/// decoder state), so this cap bounds one build at about 1.8 GB.
pub const MAX_PIXELS: u64 = 150_000_000;
/// Longest side accepted (also the most a JPEG can encode).
pub const MAX_SIDE: u32 = 65_535;
/// Decoder allocation cap: `MAX_PIXELS` at 4 bytes per pixel.
pub const MAX_DECODE_BYTES: u64 = MAX_PIXELS * 4;

#[derive(Debug, Clone, PartialEq)]
pub struct TileInfo {
    pub width: u32,
    pub height: u32,
    pub scale_factors: Vec<u32>,
}

/// The image at one scale factor: `ceil(W/s)` × `ceil(H/s)`, which is what
/// OpenSeadragon computes for the level (`Math.ceil(this.width * scale)`).
#[derive(Debug, Clone, Copy)]
struct Level {
    scale: u32,
    width: u32,
    height: u32,
}

impl Level {
    fn new(full: (u32, u32), scale: u32) -> Self {
        Level { scale, width: full.0.div_ceil(scale), height: full.1.div_ceil(scale) }
    }
    fn is_single_tile(&self, tile: u32) -> bool {
        self.width <= tile && self.height <= tile
    }
}

/// One file to write: where it goes, and the rectangle of its level it shows.
#[derive(Debug)]
struct TileJob {
    /// `{region}/{size}` below `out_dir`.
    dir: PathBuf,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

/// Powers of 2 up to the first at which the whole image is a single tile,
/// plus one more (the plan fixes `[1, 2, 4]` for 1000×777 at tile 512).
fn scale_factors(full: (u32, u32), tile: u32) -> Vec<u32> {
    let mut factors = vec![1];
    let mut s = 1u32;
    while !Level::new(full, s).is_single_tile(tile) {
        s *= 2;
        factors.push(s);
    }
    factors.push(s * 2);
    factors
}

/// Every tile of one level, named the way OpenSeadragon's `getTileUrl` names it.
fn level_jobs(full: (u32, u32), tile: u32, level: Level) -> Vec<TileJob> {
    let (full_w, full_h) = (full.0 as u64, full.1 as u64);
    let step = tile as u64 * level.scale as u64; // tile edge in full-image pixels
    let mut jobs = Vec::new();
    for row in 0..level.height.div_ceil(tile) {
        for col in 0..level.width.div_ceil(tile) {
            let (x, y) = (col * tile, row * tile);
            let (w, h) = (tile.min(level.width - x), tile.min(level.height - y));
            let (rx, ry) = (col as u64 * step, row as u64 * step);
            let (rw, rh) = (step.min(full_w - rx), step.min(full_h - ry));
            let region = if rw == full_w && rh == full_h {
                "full".to_string()
            } else {
                format!("{rx},{ry},{rw},{rh}")
            };
            // OpenSeadragon writes `full` whenever the tile is as wide as the
            // image, even for a strip of a narrow page.
            let size = if w as u64 == full_w { "full".to_string() } else { format!("{w},") };
            jobs.push(TileJob { dir: Path::new(&region).join(size), x, y, w, h });
        }
    }
    jobs
}

/// Where the tile at column `col`, row `row` of the level with scale factor `scale` lives below a
/// pyramid directory written by [`build_pyramid`] for an image of size `full` and tile edge `tile`:
/// `{region}/{size}/0/default.jpg`, the URL OpenSeadragon asks for. `None` when the tile is outside
/// the level. Readers (the shared tile cache) use this so the names can never drift from the writer.
pub fn tile_rel_path(full: (u32, u32), tile: u32, scale: u32, col: u32, row: u32) -> Option<String> {
    if tile == 0 || scale == 0 || full.0 == 0 || full.1 == 0 {
        return None;
    }
    let level = Level::new(full, scale);
    if col >= level.width.div_ceil(tile) || row >= level.height.div_ceil(tile) {
        return None;
    }
    let (full_w, full_h) = (full.0 as u64, full.1 as u64);
    let step = tile as u64 * scale as u64;
    let w = tile.min(level.width - col * tile);
    let (rx, ry) = (col as u64 * step, row as u64 * step);
    let (rw, rh) = (step.min(full_w - rx), step.min(full_h - ry));
    let region = if rw == full_w && rh == full_h { "full".to_string() } else { format!("{rx},{ry},{rw},{rh}") };
    let size = if w as u64 == full_w { "full".to_string() } else { format!("{w},") };
    Some(format!("{region}/{size}/0/default.jpg"))
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> TileError + '_ {
    move |source| TileError::Io { path: path.to_path_buf(), source }
}

fn write_tile(level_img: &RgbImage, out_dir: &Path, job: &TileJob) -> Result<()> {
    let dir = out_dir.join(&job.dir).join("0");
    std::fs::create_dir_all(&dir).map_err(io_err(&dir))?;
    let path = dir.join("default.jpg");
    let tile = imageops::crop_imm(level_img, job.x, job.y, job.w, job.h).to_image();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode(tile.as_raw(), job.w, job.h, ExtendedColorType::Rgb8)
        .map_err(|source| TileError::Image { path: path.clone(), source })?;
    std::fs::write(&path, jpeg).map_err(io_err(&path))
}

fn open_reader(src: &Path) -> Result<image::ImageReader<std::io::BufReader<std::fs::File>>> {
    image::ImageReader::open(src).map_err(io_err(src))?.with_guessed_format().map_err(io_err(src))
}

/// Decode `src` to RGB, refusing anything over the size limits. The size
/// comes from the header, so an oversize file is refused before any pixel
/// buffer is allocated.
pub fn decode_source(src: &Path) -> Result<RgbImage> {
    let image_err = |source| TileError::Image { path: src.to_path_buf(), source };
    let (width, height) = open_reader(src)?.into_dimensions().map_err(image_err)?;
    if width == 0 || height == 0 {
        return Err(TileError::Invalid(format!("{}: image has no pixels", src.display())));
    }
    if width > MAX_SIDE || height > MAX_SIDE || width as u64 * height as u64 > MAX_PIXELS {
        return Err(TileError::Oversize { path: src.to_path_buf(), width, height });
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let mut reader = open_reader(src)?;
    reader.limits(limits);
    Ok(reader.decode().map_err(image_err)?.into_rgb8())
}

/// True for the directory names this module writes: `full` or `x,y,w,h`.
fn is_region_dir(name: &str) -> bool {
    let parts: Vec<&str> = name.split(',').collect();
    name == "full"
        || (parts.len() == 4
            && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())))
}

/// Remove the tiles of an earlier build, so a rebuild with another tile size
/// or source leaves no orphans. Only region directories are touched.
fn clear_old_tiles(out_dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(out_dir).map_err(io_err(out_dir))? {
        let entry = entry.map_err(io_err(out_dir))?;
        let path = entry.path();
        if path.is_dir() && entry.file_name().to_str().is_some_and(is_region_dir) {
            std::fs::remove_dir_all(&path).map_err(io_err(&path))?;
        }
    }
    Ok(())
}

/// Decode `src` and write its tile pyramid and `info.json` under `out_dir`.
/// `id_url` is written verbatim as the `info.json` `@id`.
///
/// `info.json` is removed before anything else and written last, so its
/// presence means the pyramid beside it is complete, also after a failed
/// rebuild. Tiles of an earlier build in `out_dir` are removed.
pub fn build_pyramid(src: &Path, out_dir: &Path, id_url: &str, tile: u32) -> Result<TileInfo> {
    remove_info(out_dir)?;
    if tile == 0 {
        return Err(TileError::Invalid("tile size must be at least 1".into()));
    }
    let source = decode_source(src)?;
    build_pyramid_from_image(&source, out_dir, id_url, tile)
}

fn remove_info(out_dir: &Path) -> Result<()> {
    let info_path = out_dir.join("info.json");
    match std::fs::remove_file(&info_path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io_err(&info_path)(e)),
        _ => Ok(()),
    }
}

/// [`build_pyramid`] of an image already in memory (a rendering made in-process): the same
/// files, without encoding and decoding a full-size intermediate.
pub fn build_pyramid_from_image(source: &RgbImage, out_dir: &Path, id_url: &str, tile: u32) -> Result<TileInfo> {
    remove_info(out_dir)?;
    if tile == 0 {
        return Err(TileError::Invalid("tile size must be at least 1".into()));
    }
    let full = source.dimensions();
    if full.0 == 0 || full.1 == 0 {
        return Err(TileError::Invalid("image has no pixels".into()));
    }
    let info_path = out_dir.join("info.json");

    std::fs::create_dir_all(out_dir).map_err(io_err(out_dir))?;
    clear_old_tiles(out_dir)?;

    let factors = scale_factors(full, tile);
    let levels: Vec<Level> = factors.iter().map(|&s| Level::new(full, s)).collect();

    // Two levels of a 1-pixel-wide image can map to the same name; the
    // larger level (listed first) keeps it.
    let mut seen = HashSet::new();
    let work: Vec<(Level, Vec<TileJob>)> = levels
        .iter()
        .map(|&level| {
            let mut jobs = level_jobs(full, tile, level);
            jobs.retain(|j| seen.insert(j.dir.clone()));
            (level, jobs)
        })
        .collect();

    // One level at a time, each halved from the one before, so memory holds
    // the source and at most two levels. Only tile writing is parallel.
    let mut smaller: Option<RgbImage> = None;
    for (level, jobs) in &work {
        if level.scale > 1 {
            let previous = smaller.as_ref().unwrap_or(source);
            let next = imageops::resize(previous, level.width, level.height, FilterType::Lanczos3);
            smaller = Some(next);
        }
        let level_img = smaller.as_ref().unwrap_or(source);
        jobs.par_iter().try_for_each(|job| write_tile(level_img, out_dir, job))?;
    }

    // `sizes` lists the whole-image renditions that exist as files, smallest first.
    let sizes: Vec<_> = levels
        .iter()
        .rev()
        .filter(|l| l.is_single_tile(tile))
        .map(|l| json!({ "width": l.width, "height": l.height }))
        .collect();
    let info = json!({
        "@context": "http://iiif.io/api/image/2/context.json",
        "@id": id_url,
        "protocol": "http://iiif.io/api/image",
        "width": full.0,
        "height": full.1,
        "profile": ["http://iiif.io/api/image/2/level0.json"],
        "tiles": [{ "width": tile, "scaleFactors": factors }],
        "sizes": sizes,
    });
    let text = serde_json::to_string_pretty(&info).expect("info.json serializes");
    let tmp = out_dir.join("info.json.part");
    std::fs::write(&tmp, text).map_err(io_err(&tmp))?;
    std::fs::rename(&tmp, &info_path).map_err(io_err(&info_path))?;

    Ok(TileInfo { width: full.0, height: full.1, scale_factors: factors })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_factors_end_one_past_the_first_single_tile_level() {
        assert_eq!(scale_factors((1000, 777), 512), [1, 2, 4]);
        assert_eq!(scale_factors((512, 512), 512), [1, 2]);
        assert_eq!(scale_factors((513, 512), 512), [1, 2, 4]);
        assert_eq!(scale_factors((9078, 3777), 512), [1, 2, 4, 8, 16, 32, 64]);
    }

    #[test]
    fn tile_rel_path_matches_the_writer() {
        for &(full, tile) in &[((1000u32, 777u32), 512u32), ((9078, 3777), 512), ((512, 512), 512), ((513, 40), 256)] {
            for scale in scale_factors(full, tile) {
                let level = Level::new(full, scale);
                let jobs = level_jobs(full, tile, level);
                let cols = level.width.div_ceil(tile);
                for (i, j) in jobs.iter().enumerate() {
                    let (col, row) = (i as u32 % cols, i as u32 / cols);
                    let want = format!("{}/0/default.jpg", j.dir.to_string_lossy());
                    assert_eq!(tile_rel_path(full, tile, scale, col, row).as_deref(), Some(want.as_str()), "{full:?} s{scale} {col},{row}");
                }
                assert_eq!(tile_rel_path(full, tile, scale, cols, 0), None);
            }
        }
    }

    #[test]
    fn only_region_directories_are_cleared() {
        for name in ["full", "0,0,512,512", "1024,512,7,301"] {
            assert!(is_region_dir(name), "{name}");
        }
        for name in ["notes", "info.json", "0,0,512", "0,0,512,512,1", "0,,5,5", "a,0,5,5", "-1,0,5,5", ""] {
            assert!(!is_region_dir(name), "{name}");
        }
    }
}

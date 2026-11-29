//! `ws tiles`: build tile pyramids, skipping pages that are already current.
//!
//! Pages are built one at a time: the memory bound of `build_pyramid` is per
//! build, and each build is already parallel across tiles. Rayon's thread
//! count is `RAYON_NUM_THREADS` if set, otherwise 4 (the machine is shared).
use crate::Ctx;
use clap::Args as ClapArgs;
use std::path::Path;
use std::time::Instant;
use ws_core::Page;
use ws_library::tiles::{build_pyramid, DEFAULT_TILE};

/// Thread count when `RAYON_NUM_THREADS` is not set.
const DEFAULT_THREADS: usize = 4;
/// Written beside `info.json`: the sha256 of the image the pyramid was built from.
const SOURCE_SHA_FILE: &str = "source.sha256";

#[derive(ClapArgs)]
pub struct Args {
    #[arg(long)]
    slug: String,
    /// Tile edge in pixels.
    #[arg(long, default_value_t = DEFAULT_TILE)]
    tile: u32,
}

/// The `@id` written into a page's `info.json`: path-absolute, so
/// OpenSeadragon resolves tiles against whichever host serves the page.
fn id_url(slug: &str, page: &str) -> String {
    format!("/iiif/{slug}/{page}")
}

fn is_current(out_dir: &Path, id: &str, sha: &str) -> bool {
    let info = std::fs::read_to_string(out_dir.join("info.json")).ok();
    let info_id = info
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["@id"].as_str().map(str::to_string));
    let built_from = std::fs::read_to_string(out_dir.join(SOURCE_SHA_FILE)).ok();
    info_id.as_deref() == Some(id) && built_from.as_deref().map(str::trim) == Some(sha)
}

enum Outcome {
    Built,
    Current,
}

fn build_page(library: &Path, slug: &str, page: &Page, tile: u32) -> Result<Outcome, Box<dyn std::error::Error>> {
    let out_dir = library.join("manuscripts").join(slug).join("tiles").join(&page.page);
    let sha = &page.image.sha256;
    if is_current(&out_dir, &id_url(slug, &page.page), sha) {
        return Ok(Outcome::Current);
    }
    // Invalidate the marker first: a crash mid-build must not leave a stale match.
    let _ = std::fs::remove_file(out_dir.join(SOURCE_SHA_FILE));
    build_pyramid(&library.join(&page.image.rel_path), &out_dir, &id_url(slug, &page.page), tile)?;
    std::fs::write(out_dir.join(SOURCE_SHA_FILE), sha)?;
    Ok(Outcome::Built)
}

pub fn run(ctx: &Ctx, args: Args) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var_os("RAYON_NUM_THREADS").is_none() {
        rayon::ThreadPoolBuilder::new().num_threads(DEFAULT_THREADS).build_global()?;
    }
    let store = ctx.open_store()?;
    let pages = store.list_pages(&args.slug)?;
    if pages.is_empty() {
        return Err(format!("no pages for manuscript {:?}: import it first", args.slug).into());
    }
    let started = Instant::now();
    let (mut built, mut skipped, mut failed) = (0, 0, Vec::new());
    for page in &pages {
        match build_page(&ctx.cfg.library_dir, &args.slug, page, args.tile) {
            Ok(Outcome::Built) => built += 1,
            Ok(Outcome::Current) => skipped += 1,
            Err(e) => failed.push((page.page.clone(), e.to_string())),
        }
    }
    println!("built {built}, skipped {skipped}, failed {} ({:.1}s)", failed.len(), started.elapsed().as_secs_f64());
    for (page, reason) in &failed {
        println!("failed {page}: {reason}");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("{} page(s) failed", failed.len()).into())
    }
}

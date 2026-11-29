//! Time and peak memory of a built-in filter render (every filter, tiled) of a synthetic page.
//!
//! ```sh
//! cargo run --release -p ws-api --example filters_bench -- 6000 8000
//! ```
//! Prints the time per filter (render only, on the tile pool) and for the whole render with
//! tiles, and the process's peak resident memory. Uses a temporary directory, removed after.
use std::time::Instant;

fn peak_rss_mb() -> f64 {
    // SAFETY: getrusage writes into the struct it is given.
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut r) };
    // ru_maxrss is in KiB on Linux, bytes on macOS
    let kib = if cfg!(target_os = "macos") { r.ru_maxrss as f64 / 1024.0 } else { r.ru_maxrss as f64 };
    kib / 1024.0
}

fn main() {
    let args: Vec<u32> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (w, h) = (args.first().copied().unwrap_or(6000), args.get(1).copied().unwrap_or(8000));
    let dir = tempfile::tempdir().expect("temp dir");
    let root = dir.path().canonicalize().expect("temp dir");
    let (library, cache) = (root.join("library"), root.join("cache"));
    std::fs::create_dir_all(library.join("ms")).expect("library");
    // parchment-like ground with darker strokes and noise
    let mut s = 0x2545f4914f6cdd1du64;
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let n = (s % 17) as i32 - 8;
        let stroke = ((x / 7 + y / 23) % 31 == 0) as i32 * 90;
        let v = |base: i32| (base - stroke + n).clamp(0, 255) as u8;
        image::Rgb([v(205), v(185), v(150)])
    });
    let path = library.join("ms/page.jpg");
    img.save_with_format(&path, image::ImageFormat::Jpeg).expect("write page");
    drop(img);
    println!("synthetic page {w}x{h} ({:.1} Mpx), peak RSS before rendering {:.0} MiB", w as f64 * h as f64 / 1e6, peak_rss_mb());

    // the filters alone, at the server's thread count
    let pool = rayon::ThreadPoolBuilder::new().num_threads(3).build().expect("pool");
    let src = image::open(&path).expect("decode").into_rgb8();
    let mut out = image::RgbImage::new(w, h);
    for f in ws_filters::FILTERS {
        let t = Instant::now();
        pool.install(|| ws_filters::apply(f.id, &src, &mut out)).expect("filter");
        println!("  {:<15} {:>7.0} ms", f.id, t.elapsed().as_secs_f64() * 1e3);
    }
    drop((src, out));

    let page = ws_core::Page {
        manuscript: "m".into(),
        page: "p".into(),
        label: "p".into(),
        order: 1,
        image: ws_core::ImageVersion { sha256: "0123456789abcdef".into(), width: w, height: h, rel_path: "ms/page.jpg".into() },
    };
    let t = Instant::now();
    let r = ws_api::image_layers::render_builtin(&cache, &library, &page, None, None).expect("render");
    println!("full render with tiles: {} layers in {:.1} s; peak RSS {:.0} MiB", r.layers.len(), t.elapsed().as_secs_f64(), peak_rss_mb());
}

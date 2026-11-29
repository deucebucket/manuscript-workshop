//! `ws-native`: the manuscript workshop as a desktop app. It links the core crates directly (no
//! HTTP): the same database (SQLite, WAL, so the server may run at the same time and picks up
//! what this app writes) and the same tile and overlay caches as `ws serve`.
mod addons;
mod app;
mod overlay;
mod viewer;

use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(about = "Native desktop client of the manuscript workshop")]
struct Cli {
    /// Path of workshop.toml (the server's config). Default: $WS_CONFIG, then the platform config
    /// directory, where a starter config is written on first run. The current directory is never
    /// searched unless `--dev` is given.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Developer convenience: inside a workshop source checkout, use its `config/workshop.toml`.
    #[arg(long)]
    dev: bool,
    /// Use this data directory (database, library) instead of the config's.
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Use this cache directory instead of the config's.
    #[arg(long)]
    cache_dir: Option<PathBuf>,
    /// Page to open first, as `<manuscript>/<page>`.
    #[arg(long)]
    page: Option<String>,
    /// GPU texture budget in MiB (also `[native] gpu_budget_mb` in the config).
    #[arg(long)]
    gpu_budget_mb: Option<usize>,
    /// Benchmark: step through this many pages from the first one, print load timings as JSON
    /// lines, then quit.
    #[arg(long, default_value_t = 0)]
    tour: usize,
    /// Write a PNG of the window once the view has finished loading, then quit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
    /// Overlay layers switched on at start, comma separated (also remembered while the app runs).
    #[arg(long, value_delimiter = ',')]
    overlays: Vec<String>,
    /// Window size, `WxH`.
    #[arg(long, default_value = "1600x1000")]
    size: String,
}

/// Options the app reads at run time.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub page: Option<String>,
    pub tour: usize,
    pub screenshot: Option<PathBuf>,
    pub texture_budget: usize,
    pub overlays: Vec<String>,
}

/// The optional `[native]` section of workshop.toml (the server ignores it, with a warning).
#[derive(Debug, Default, serde::Deserialize)]
struct NativeSection {
    gpu_budget_mb: Option<usize>,
    /// Who writes from this app (default: `local_user`, or the first `allow_logins` user name in proxy mode).
    author: Option<String>,
}

fn native_section(path: &std::path::Path) -> NativeSection {
    #[derive(serde::Deserialize)]
    struct Whole {
        #[serde(default)]
        native: Option<NativeSection>,
    }
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| toml::from_str::<Whole>(&t).ok())
        .and_then(|w| w.native)
        .unwrap_or_default()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let cwd = std::env::current_dir()?;
    let config_path = ws_api::paths::locate_config(cli.config.as_deref(), cli.dev.then_some(cwd.as_path())).ok_or("no --config given and no platform config directory")?;
    if !config_path.exists() && cli.config.is_none() {
        // First run: a starter config with data and cache in the platform's standard places.
        let dirs = ws_api::paths::platform_dirs().ok_or("no platform data directory: give --config")?;
        let data = cli.data_dir.clone().unwrap_or(dirs.data);
        let cache = cli.cache_dir.clone().unwrap_or(dirs.cache);
        ws_api::paths::write_default_config(&config_path, &data, &cache)?;
        eprintln!("ws-native: wrote a starter config to {}", config_path.display());
    }
    let opts = ws_api::paths::load_options(cli.config.as_deref(), cli.dev.then_some(cwd.as_path()), &config_path);
    let mut cfg = ws_api::Config::load_with(&config_path, opts)?;
    eprintln!("ws-native: config {}", std::path::absolute(&config_path).unwrap_or(config_path.clone()).display());
    cfg.override_dirs(cli.data_dir.clone(), cli.cache_dir.clone());
    std::fs::create_dir_all(&cfg.data_dir)?;
    let native = native_section(&config_path);
    let store = ws_store::Store::open(&cfg.data_dir.join("workshop.db"))?;
    let tiles = ws_tiles::TileCache::new(&cfg.library_dir, cfg.layers_cache_dir(), ws_tiles::DEFAULT_MEMORY_BUDGET);
    let budget_mb = cli.gpu_budget_mb.or(native.gpu_budget_mb).unwrap_or(384).clamp(64, 8192);
    let opts = RunOptions { page: cli.page, tour: cli.tour, screenshot: cli.screenshot, texture_budget: budget_mb << 20, overlays: cli.overlays };
    let overlays = ws_overlay::OverlayCache::new(cfg.cache_dir().join("overlays"));
    let author = native.author.clone().unwrap_or_else(|| {
        if cfg.local_mode { cfg.local_user.clone() } else { cfg.allow_logins.values().next().cloned().unwrap_or_else(|| cfg.local_user.clone()) }
    });
    let user: ws_core::Author = author.parse().map_err(|e| format!("[native] author {author:?}: {e}"))?;
    let addons = addons::Addons::new(store.clone(), user, cfg.counts.fields.clone(), Some(ws_addon::addons_dir(&config_path, &cfg.data_dir)), ws_addon::approvals_path(&config_path));
    let (w, h) = cli.size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1600.0, 1000.0));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Manuscript workshop").with_app_id("manuscript-workshop").with_inner_size([w, h]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native("Manuscript workshop", options, Box::new(move |cc| Ok(Box::new(app::NativeApp::new(cc, store, tiles, overlays, addons, opts)))))?;
    Ok(())
}

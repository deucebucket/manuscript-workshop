//! `ws-native`: the manuscript workshop as a desktop app. It links the core crates directly (no
//! HTTP): the same database (SQLite, WAL, so the server may run at the same time and picks up
//! what this app writes) and the same tile and overlay caches as `ws serve`.
mod addons;
mod app;
mod applog;
mod automate;
mod commands;
mod crop;
mod dialogs;
mod filters;
mod fontpack;
mod frame;
mod import;
mod instance;
mod library;
mod menu;
mod notes;
mod overlay;
mod pagetools;
mod panels;
mod script;
mod shelf;
mod textpane;
mod theme;
mod toolbar;
mod viewbar;
mod viewer;
mod viewtools;
mod widgets;
mod workspace;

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
    /// Developer convenience: inside a workshop source checkout, use the checkout's
    /// `config/workshop.toml` (create it from `config/workshop.example.toml`). Without that file
    /// the normal lookup is used, with a warning.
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
    /// Open the Add window on this link or path at start (automation and screenshots).
    #[arg(long)]
    add: Option<String>,
    /// With `--add`: start the import as soon as the preview is ready.
    #[arg(long, requires = "add")]
    add_start: bool,
    /// Window size, `WxH`.
    #[arg(long, default_value = "1600x1000")]
    size: String,
    /// Start with this layout: `reading`, `transcribing`, `comparing` or a saved layout's name.
    #[arg(long)]
    layout: Option<String>,
    /// Theme: `system` (default), `light` or `dark` (remembered like the menu choice).
    #[arg(long, value_parser = parse_theme)]
    theme: Option<theme::ThemePref>,
    /// Open the command palette at start, optionally with this text typed in.
    #[arg(long, num_args = 0..=1, default_missing_value = "")]
    palette: Option<String>,
    /// Tear this panel off into a floating window at start (a panel id such as `inspector`).
    #[arg(long)]
    float: Option<String>,
    /// Turn animations off.
    #[arg(long)]
    reduced_motion: bool,
    /// Where the workspace (layout, toolbars, theme) is kept. Default: the platform data
    /// directory. Automation runs (`--screenshot`, `--tour`) read it but never write it.
    #[arg(long)]
    ui_state: Option<PathBuf>,
    /// Run a script of UI actions (see the `script` module docs), then quit; the exit status is
    /// 1 when a step fails.
    #[arg(long)]
    script: Option<PathBuf>,
    /// With `--script`: only parse and check it (no window), then quit.
    #[arg(long, requires = "script")]
    script_check: bool,
}

fn parse_theme(s: &str) -> Result<theme::ThemePref, String> {
    theme::ThemePref::parse(s).ok_or_else(|| format!("{s:?}: use system, light or dark"))
}

/// Options the app reads at run time.
#[derive(Debug, Clone)]
pub struct RunOptions {
    pub page: Option<String>,
    pub tour: usize,
    pub screenshot: Option<PathBuf>,
    pub texture_budget: usize,
    pub overlays: Vec<String>,
    pub layout: Option<String>,
    pub theme: Option<theme::ThemePref>,
    pub palette: Option<String>,
    pub float: Option<String>,
    pub reduced_motion: bool,
    /// The workspace file's directory, and whether to write it.
    pub ui_dir: Option<PathBuf>,
    pub persist: bool,
    pub library_dir: PathBuf,
    pub web_url: Option<String>,
    /// Another app holds this data directory.
    pub other_instance: bool,
    pub script: Option<script::Script>,
    /// Image filters: which renderer and where the renderings are cached.
    pub filters: filters::Setup,
    /// Who writes notes, items and line positions from this app.
    pub author: ws_core::Author,
    /// An assistant is configured (its tools show only then).
    pub assistant: bool,
}

/// The web app on this machine: the browser listener, with a wildcard bind read as loopback.
fn default_web_url(bind: std::net::SocketAddr) -> String {
    let host = match bind.ip() {
        std::net::IpAddr::V4(ip) if ip.is_unspecified() => "127.0.0.1".to_string(),
        std::net::IpAddr::V6(ip) if ip.is_unspecified() => "[::1]".to_string(),
        std::net::IpAddr::V6(ip) => format!("[{ip}]"),
        ip => ip.to_string(),
    };
    format!("http://{host}:{}", bind.port())
}

/// The optional `[native]` section of workshop.toml (the server ignores it, with a warning).
#[derive(Debug, Default, serde::Deserialize)]
struct NativeSection {
    gpu_budget_mb: Option<usize>,
    /// Who writes from this app (one of the `allow_logins` user names).
    author: Option<String>,
    /// Address of the web app, for "Open in browser". Default: the config's `browser_bind`.
    web_url: Option<String>,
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
    // `ws-native --font-check-worker`: the font-check worker (see `fontpack`), started by this app
    // for every font it loads. Handled before anything else (no window, no config).
    if std::env::args_os().nth(1).is_some_and(|a| a == fontpack::WORKER_ARG) {
        std::process::exit(ws_api::fontguard::worker_main(Some(&fontpack::egui_trial)));
    }
    let cli = Cli::parse();
    let script = match &cli.script {
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let s = script::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            let problems = script::check(&s, &commands::Registry::new(commands::core::core()));
            if !problems.is_empty() {
                return Err(format!("{}:\n{}", path.display(), problems.join("\n")).into());
            }
            if cli.script_check {
                println!("{}: {} step(s), ok", path.display(), s.steps.len());
                return Ok(());
            }
            Some(s)
        }
        None => None,
    };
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
    let ui_dir = cli.ui_state.clone().or_else(|| ws_api::paths::platform_dirs().map(|d| d.data.join("native")));
    let persist = cli.screenshot.is_none() && cli.tour == 0 && script.is_none();
    let opts = RunOptions {
        page: cli.page,
        tour: cli.tour,
        screenshot: cli.screenshot,
        texture_budget: budget_mb << 20,
        overlays: cli.overlays,
        layout: cli.layout,
        theme: cli.theme,
        palette: cli.palette,
        float: cli.float,
        reduced_motion: cli.reduced_motion,
        ui_dir,
        persist,
        library_dir: cfg.library_dir.clone(),
        web_url: native.web_url.clone().or_else(|| Some(default_web_url(cfg.browser_bind))),
        other_instance: false,
        script,
        filters: filters::Setup::from_config(&cfg),
        author: "owner".parse().expect("a plain user name"),
        assistant: cfg.assistant.is_some(),
    };
    // One app per data directory (automation runs only read, so they skip the lock).
    let mut opts = opts;
    let _lock = if persist {
        match instance::acquire(&cfg.data_dir) {
            instance::Acquired::Mine(l) => Some(l),
            instance::Acquired::Taken => {
                opts.other_instance = true;
                None
            }
            instance::Acquired::Unavailable(e) => {
                eprintln!("ws-native: no instance lock ({e}); running anyway");
                None
            }
        }
    } else {
        None
    };
    let overlays = ws_overlay::OverlayCache::new(cfg.cache_dir().join("overlays"));
    let author = native.author.clone().or_else(|| cfg.allow_logins.values().next().cloned()).unwrap_or_else(|| "owner".into());
    let user: ws_core::Author = author.parse().map_err(|e| format!("[native] author {author:?}: {e}"))?;
    opts.author = user.clone();
    let addons = addons::Addons::new(store.clone(), user.clone(), cfg.counts.fields.clone(), Some(ws_addon::addons_dir(&config_path, &cfg.data_dir)), ws_addon::approvals_path(&config_path));
    let env = std::sync::Arc::new(import::env::ImportEnv::new(&cfg, store.clone(), tiles.clone(), user.clone()));
    let add_flags = import::AddFlags { input: cli.add.clone(), start: cli.add_start };
    let (w, h) = cli.size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1600.0, 1000.0));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Manuscript workshop").with_app_id("manuscript-workshop").with_inner_size([w, h]).with_min_inner_size([480.0, 360.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native("Manuscript workshop", options, Box::new(move |cc| Ok(Box::new({ let import = import::ImportUi::new(env.clone(), &cc.egui_ctx, add_flags.clone()); app::NativeApp::new(cc, store, tiles, overlays, addons, opts, import) }))))?;
    match script::exit_code() {
        0 => Ok(()),
        code => std::process::exit(code),
    }
}

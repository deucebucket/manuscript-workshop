//! `ws`: administration of the manuscript workshop.
mod cmd_addon;
mod cmd_agent;
mod cmd_add;
mod cmd_pick;
mod cmd_backup;
mod cmd_font;
mod cmd_import;
mod cmd_layers;
mod cmd_search;
mod cmd_serve;
mod cmd_texts;
mod cmd_tiles;

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;
use ws_api::Config;
use ws_store::Store;


#[derive(Parser)]
#[command(name = "ws", version, about = "Manuscript workshop administration")]
struct Cli {
    #[command(flatten)]
    common: Common,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Common {
    /// Path of workshop.toml. Default: $WS_CONFIG, then the platform config directory (see
    /// `ws init`). The current directory is never searched unless `--dev` is given.
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Developer convenience: inside a workshop source checkout, use the checkout's
    /// `config/workshop.toml` (create it from `config/workshop.example.toml`). Without that file
    /// the normal lookup is used, with a warning.
    #[arg(long, global = true)]
    dev: bool,
    /// Use this data directory (database, snapshots) instead of the config's.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,
    /// Use this cache directory instead of the config's.
    #[arg(long, global = true)]
    cache_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Mirror a manuscript from an IIIF Presentation manifest (URL or file).
    ImportIiif(cmd_import::IiifArgs),
    /// Import a folder of page images as a manuscript.
    ImportFolder(cmd_import::FolderArgs),
    /// Import a transcription file (plain, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV, hOCR) as a text layer.
    ImportText(cmd_texts::Args),
    /// Search open IIIF aggregators for manuscripts (official APIs, robots.txt honoured, rate limited).
    Search(cmd_search::Args),
    /// Add a manuscript: a folder or zip of images, a PDF, an IIIF manifest or collection
    /// (URL or file), a catalogue or viewer page URL, or a CSV/TSV catalogue (`--catalogue`).
    Import(cmd_add::ImportArgs),
    /// Remove a manuscript added by an import: its pages, library directory and tiles.
    /// Notes and records that point at it are kept and counted.
    Remove(cmd_add::RemoveArgs),
    /// Build the tile pyramids of a manuscript's pages.
    Tiles(cmd_tiles::Args),
    /// Image layers (filters): pre-render the configured layers, show or clear the cache.
    #[command(subcommand)]
    Layers(cmd_layers::Command),
    /// Manuscript fonts: list, check, add or remove a manuscript's fonts.
    #[command(subcommand)]
    Font(cmd_font::Command),
    /// Sandboxed add-ons: list them and approve or revoke what they may do.
    #[command(subcommand)]
    Addon(cmd_addon::Command),
    /// Manage agent tokens.
    #[command(subcommand)]
    Agent(cmd_agent::Command),
    /// Snapshot the database and copy the configured paths to an rclone remote.
    Backup(cmd_backup::BackupArgs),
    /// Restore a backup from an rclone remote into a fresh directory.
    Restore(cmd_backup::RestoreArgs),
    /// Run the workshop: the browser listener (and the agent listener if `agent_api` is on).
    /// SIGHUP re-reads `[counts]`, `[assistant] label`, `[layers] prerender` and `[views]`.
    Serve,
    /// Write a starter config to the platform config directory (or `--config`), with data and
    /// cache in the platform's standard directories. Never overwrites a file.
    Init,
    /// Show which config file, directories, web app and listeners are in use.
    Paths,
}

/// Everything a subcommand needs from the config.
pub struct Ctx {
    pub cfg: Config,
    /// The config file that was loaded (add-on approvals live beside it).
    pub config_path: PathBuf,
}

/// Loads the config again the way `ws` first did (for SIGHUP).
pub type Reloader = Box<dyn Fn() -> Result<Config, Box<dyn std::error::Error + Send + Sync>> + Send + 'static>;

impl Ctx {
    fn load(common: &Common) -> Result<Ctx, Box<dyn std::error::Error>> {
        let path = config_path(common)?;
        let cfg = load_config(common, &path).map_err(|e| e as Box<dyn std::error::Error>)?;
        eprintln!("ws: config {}", std::path::absolute(&path).unwrap_or(path.clone()).display());
        Ok(Ctx { cfg, config_path: path })
    }

    /// Open the database in `data_dir`, creating the directory if needed.
    pub fn open_store(&self) -> Result<Store, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&self.cfg.data_dir)?;
        Ok(Store::open(&self.cfg.data_dir.join("workshop.db"))?)
    }
}

fn load_config(common: &Common, path: &std::path::Path) -> Result<Config, Box<dyn std::error::Error + Send + Sync>> {
    let cwd = std::env::current_dir()?;
    let opts = ws_api::paths::load_options(common.config.as_deref(), common.dev.then_some(cwd.as_path()), path);
    let mut cfg = Config::load_with(path, opts)?;
    cfg.override_dirs(common.data_dir.clone(), common.cache_dir.clone());
    Ok(cfg)
}

/// A [`Reloader`] for the config at `path`, with the same flags.
fn reloader(common: &Common, path: PathBuf) -> Reloader {
    let (config, dev, data_dir, cache_dir) = (common.config.clone(), common.dev, common.data_dir.clone(), common.cache_dir.clone());
    Box::new(move || load_config(&Common { config: config.clone(), dev, data_dir: data_dir.clone(), cache_dir: cache_dir.clone() }, &path))
}

fn config_path(common: &Common) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let cwd = std::env::current_dir()?;
    let dev = common.dev.then_some(cwd.as_path());
    ws_api::paths::locate_config(common.config.as_deref(), dev).ok_or_else(|| "no --config given and no platform config directory".into())
}

/// `ws init`
fn init(common: &Common) -> Result<(), Box<dyn std::error::Error>> {
    let path = config_path(common)?;
    let dirs = ws_api::paths::platform_dirs();
    let data = common.data_dir.clone().or_else(|| dirs.as_ref().map(|d| d.data.clone())).ok_or("give --data-dir")?;
    let cache = common.cache_dir.clone().or_else(|| dirs.as_ref().map(|d| d.cache.clone())).ok_or("give --cache-dir")?;
    if ws_api::paths::write_default_config(&path, &data, &cache)? {
        println!("{}", path.display());
        if let Ok(cfg) = Config::load(&path) {
            eprintln!("ws: wrote a local-mode config; `ws serve` will listen on http://{}", cfg.browser_bind);
        }
    } else {
        eprintln!("ws: {} already exists; left as it is", path.display());
    }
    Ok(())
}

/// `ws paths`
fn paths(ctx: &Ctx) {
    let cfg = &ctx.cfg;
    let web_found = cfg.web_dist.join("index.html").is_file();
    println!("config file:  {}", std::path::absolute(&ctx.config_path).unwrap_or(ctx.config_path.clone()).display());
    println!("data dir:     {}", cfg.data_dir.display());
    println!("library dir:  {}", cfg.library_dir.display());
    println!("cache dir:    {}", cfg.cache_dir().display());
    println!("web app:      {}{}", cfg.web_dist.display(), if web_found { "" } else { " (not found)" });
    println!("add-ons dir:  {}", ws_addon::addons_dir(&ctx.config_path, &cfg.data_dir).display());
    println!("approvals:    {}", ws_addon::approvals_path(&ctx.config_path).display());
    println!("auth mode:    {}", cfg.mode_name());
    println!("browser:      http://{}", cfg.browser_bind);
    let agent = if cfg.agent_api { format!("http://{}", cfg.agent_bind) } else { "off".to_string() };
    println!("agent API:    {agent}");
    if !web_found {
        for c in ws_api::paths::web_dist_candidates() {
            println!("  web app looked for in: {}", c.display());
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    if matches!(cli.command, Command::Init) {
        return init(&cli.common);
    }
    let ctx = Ctx::load(&cli.common)?;
    let reload = reloader(&cli.common, ctx.config_path.clone());
    match cli.command {
        Command::ImportIiif(a) => cmd_import::iiif(&ctx, a),
        Command::ImportFolder(a) => cmd_import::folder(&ctx, a),
        Command::ImportText(a) => cmd_texts::run(&ctx, a),
        Command::Search(a) => cmd_search::run(&ctx, a),
        Command::Import(a) => cmd_add::import(&ctx, a),
        Command::Remove(a) => cmd_add::remove(&ctx, a),
        Command::Tiles(a) => cmd_tiles::run(&ctx, a),
        Command::Layers(c) => cmd_layers::run(ctx, c),
        Command::Font(c) => cmd_font::run(&ctx, c),
        Command::Addon(c) => cmd_addon::run(&ctx, c),
        Command::Agent(c) => cmd_agent::run(&ctx, c),
        Command::Backup(a) => cmd_backup::backup(&ctx, a),
        Command::Restore(a) => cmd_backup::restore(&ctx, a),
        Command::Init => unreachable!("handled above"),
        Command::Serve => cmd_serve::run(ctx, reload),
        Command::Paths => {
            paths(&ctx);
            Ok(())
        }
    }
}

fn main() {
    // `ws font-check-worker`: the font-check worker (see `ws_api::fontguard`), started by `ws`
    // itself for every font check. Handled before anything else (no config, no logging).
    if std::env::args_os().nth(1).is_some_and(|a| a == ws_api::fontguard::CORE_WORKER_ARG) {
        std::process::exit(ws_api::fontguard::worker_main(None));
    }
    if let Err(e) = run(Cli::parse()) {
        eprintln!("ws: {e}");
        std::process::exit(1);
    }
}

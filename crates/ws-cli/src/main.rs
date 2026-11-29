//! `ws`: administration of the manuscript workshop.
mod cmd_addon;
mod cmd_agent;
mod cmd_backup;
mod cmd_import;
mod cmd_layers;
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
    /// Developer convenience: inside a workshop source checkout, use its `config/workshop.toml`.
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
    /// Build the tile pyramids of a manuscript's pages.
    Tiles(cmd_tiles::Args),
    /// Image layers (filters): pre-render the configured layers for every page.
    #[command(subcommand)]
    Layers(cmd_layers::Command),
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
    Serve,
    /// Write a starter config to the platform config directory (or `--config`), with data and
    /// cache in the platform's standard directories. Never overwrites a file.
    Init,
    /// Show which config file and directories are in use.
    Paths,
}

/// Everything a subcommand needs from the config.
pub struct Ctx {
    pub cfg: Config,
    /// The config file that was loaded (add-on approvals live beside it).
    pub config_path: PathBuf,
}

impl Ctx {
    fn load(common: &Common) -> Result<Ctx, Box<dyn std::error::Error>> {
        let path = config_path(common)?;
        let named = common.config.is_some() || std::env::var_os(ws_api::paths::CONFIG_ENV).is_some_and(|v| !v.is_empty());
        if !named && !common.dev && !path.exists() {
            // First run: the same starter config `ws init` writes (stdout stays clean for scripts).
            write_starter(common, &path)?;
            eprintln!("ws: wrote a starter config to {}", path.display());
        }
        let cwd = std::env::current_dir()?;
        let opts = ws_api::paths::load_options(common.config.as_deref(), common.dev.then_some(cwd.as_path()), &path);
        let mut cfg = Config::load_with(&path, opts)?;
        eprintln!("ws: config {}", std::path::absolute(&path).unwrap_or(path.clone()).display());
        cfg.override_dirs(common.data_dir.clone(), common.cache_dir.clone());
        Ok(Ctx { cfg, config_path: path })
    }

    /// Open the database in `data_dir`, creating the directory if needed.
    pub fn open_store(&self) -> Result<Store, Box<dyn std::error::Error>> {
        std::fs::create_dir_all(&self.cfg.data_dir)?;
        Ok(Store::open(&self.cfg.data_dir.join("workshop.db"))?)
    }
}

fn config_path(common: &Common) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let cwd = std::env::current_dir()?;
    let dev = common.dev.then_some(cwd.as_path());
    ws_api::paths::locate_config(common.config.as_deref(), dev).ok_or_else(|| "no --config given and no platform config directory".into())
}

/// `ws init`
fn write_starter(common: &Common, path: &std::path::Path) -> Result<bool, Box<dyn std::error::Error>> {
    let dirs = ws_api::paths::platform_dirs();
    let data = common.data_dir.clone().or_else(|| dirs.as_ref().map(|d| d.data.clone())).ok_or("give --data-dir")?;
    let cache = common.cache_dir.clone().or_else(|| dirs.as_ref().map(|d| d.cache.clone())).ok_or("give --cache-dir")?;
    Ok(ws_api::paths::write_default_config(path, &data, &cache)?)
}

fn init(common: &Common) -> Result<(), Box<dyn std::error::Error>> {
    let path = config_path(common)?;
    if write_starter(common, &path)? {
        println!("{}", path.display());
    } else {
        eprintln!("ws: {} already exists; left as it is", path.display());
    }
    Ok(())
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    if matches!(cli.command, Command::Init) {
        return init(&cli.common);
    }
    let ctx = Ctx::load(&cli.common)?;
    match cli.command {
        Command::ImportIiif(a) => cmd_import::iiif(&ctx, a),
        Command::ImportFolder(a) => cmd_import::folder(&ctx, a),
        Command::ImportText(a) => cmd_texts::run(&ctx, a),
        Command::Tiles(a) => cmd_tiles::run(&ctx, a),
        Command::Layers(c) => cmd_layers::run(ctx, c),
        Command::Addon(c) => cmd_addon::run(&ctx, c),
        Command::Agent(c) => cmd_agent::run(&ctx, c),
        Command::Backup(a) => cmd_backup::backup(&ctx, a),
        Command::Restore(a) => cmd_backup::restore(&ctx, a),
        Command::Init => unreachable!("handled above"),
        Command::Serve => cmd_serve::run(ctx),
        Command::Paths => {
            paths(&ctx);
            Ok(())
        }
    }
}

fn paths(ctx: &Ctx) {
    println!("config file:  {}", std::path::absolute(&ctx.config_path).unwrap_or(ctx.config_path.clone()).display());
    println!("data dir:     {}", ctx.cfg.data_dir.display());
    println!("library dir:  {}", ctx.cfg.library_dir.display());
    println!("cache dir:    {}", ctx.cfg.cache_dir().display());
    println!("web app:      {}", ctx.cfg.web_dist.display());
    println!("browser:      http://{}", ctx.cfg.browser_bind);
    let agent = if ctx.cfg.agent_api { format!("http://{}", ctx.cfg.agent_bind) } else { "off".to_string() };
    println!("agent API:    {agent}");
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("ws: {e}");
        std::process::exit(1);
    }
}

//! `ws layers prerender`: render the configured pre-render layers (`[layers] prerender`) for every
//! page, tile them, and leave them in the same cache the server serves from. Resumable: pages that
//! already have a rendering for the current renderer version are skipped. One page at a time; the
//! renderer runs at the configured niceness with one thread, the tiler with `WS_TILE_THREADS`
//! (default here 2). Prints one line per page (a watchdog can follow the log).
use crate::Ctx;
use clap::{Args as ClapArgs, Subcommand};
use std::io::Write;
use std::time::Instant;
use tokio::sync::broadcast;
use ws_api::{prerender_page, AppState, Prerendered};

#[derive(Subcommand)]
pub enum Command {
    /// Pre-render the configured layers for every page of the manuscripts (resumable).
    Prerender(PrerenderArgs),
    /// Show how much disk the layers cache uses, per manuscript, and its limit.
    Usage,
    /// Remove cached renderings (all, one manuscript's, or one page's); they are made again when
    /// a filter is next looked at.
    Clear(ClearArgs),
}

#[derive(ClapArgs)]
pub struct ClearArgs {
    /// Only this manuscript's renderings.
    #[arg(long)]
    manuscript: Option<String>,
    /// Only this page's (needs --manuscript).
    #[arg(long, requires = "manuscript")]
    page: Option<String>,
    /// Clear everything (needed when no manuscript is given).
    #[arg(long)]
    all: bool,
}

#[derive(ClapArgs)]
pub struct PrerenderArgs {
    /// Manuscript slugs (default: every manuscript).
    #[arg(long)]
    manuscript: Vec<String>,
    /// Only these page ids.
    #[arg(long)]
    page: Vec<String>,
}

pub fn run(ctx: Ctx, c: Command) -> Result<(), Box<dyn std::error::Error>> {
    match c {
        Command::Prerender(a) => prerender(ctx, a),
        Command::Usage => usage(&ctx),
        Command::Clear(a) => clear(&ctx, a),
    }
}

fn mb(b: u64) -> String {
    format!("{:.1} MB", b as f64 / (1u64 << 20) as f64)
}

fn usage(ctx: &Ctx) -> Result<(), Box<dyn std::error::Error>> {
    let root = ctx.cfg.layers_cache_dir();
    let all = ws_api::image_layers::cache_usage(&root);
    let mut per: std::collections::BTreeMap<&str, (usize, u64)> = Default::default();
    for r in &all {
        let e = per.entry(r.manuscript.as_str()).or_default();
        e.0 += 1;
        e.1 += r.bytes;
    }
    let mut out = std::io::stdout();
    writeln!(out, "layers cache: {}", root.display())?;
    for (m, (n, b)) in &per {
        writeln!(out, "  {m}: {n} pages, {}", mb(*b))?;
    }
    let total: u64 = all.iter().map(|r| r.bytes).sum();
    let limit = ctx.cfg.layers_effective().and_then(|l| l.max_cache_bytes()).map_or("no limit".to_string(), mb);
    writeln!(out, "total: {} in {} renderings (limit: {limit}, [layers] max_cache_mb)", mb(total), all.len())?;
    Ok(())
}

fn clear(ctx: &Ctx, a: ClearArgs) -> Result<(), Box<dyn std::error::Error>> {
    if a.manuscript.is_none() && !a.all {
        return Err("name a --manuscript (and --page), or pass --all to clear the whole cache".into());
    }
    let freed = ws_api::image_layers::clear_cache(&ctx.cfg.layers_cache_dir(), a.manuscript.as_deref(), a.page.as_deref())?;
    println!("cleared {}", mb(freed));
    Ok(())
}

fn prerender(ctx: Ctx, a: PrerenderArgs) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::var("WS_TILE_THREADS").is_err() {
        std::env::set_var("WS_TILE_THREADS", "2");
    }
    let store = ctx.open_store()?;
    let slugs: Vec<String> = if a.manuscript.is_empty() {
        store.list_manuscripts()?.into_iter().map(|m| m.slug).collect()
    } else {
        a.manuscript.clone()
    };
    let mut todo = Vec::new();
    for s in &slugs {
        for p in store.list_pages(s)? {
            if a.page.is_empty() || a.page.contains(&p.page) {
                todo.push((s.clone(), p.page));
            }
        }
    }
    let (bus, _) = broadcast::channel(16);
    let state = AppState::new(store, ctx.cfg, bus);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let (n, start) = (todo.len(), Instant::now());
    let (mut done, mut present, mut failed) = (0usize, 0usize, 0usize);
    let mut out = std::io::stdout();
    writeln!(out, "prerender: {n} pages")?;
    for (i, (m, p)) in todo.iter().enumerate() {
        let t = Instant::now();
        let r = rt.block_on(prerender_page(&state, m, p));
        let secs = t.elapsed().as_secs_f64();
        match r {
            Ok(Prerendered::Rendered) => {
                done += 1;
                writeln!(out, "[{}/{n}] {m}/{p} rendered in {secs:.1}s", i + 1)?;
            }
            Ok(Prerendered::Present) => {
                present += 1;
                writeln!(out, "[{}/{n}] {m}/{p} already there", i + 1)?;
            }
            Err(e) => {
                failed += 1;
                writeln!(out, "[{}/{n}] {m}/{p} FAILED: {e}", i + 1)?;
            }
        }
        out.flush()?;
    }
    writeln!(out, "prerender done: {done} rendered, {present} already there, {failed} failed, {:.0}s", start.elapsed().as_secs_f64())?;
    if failed > 0 {
        return Err(format!("{failed} pages failed").into());
    }
    Ok(())
}

//! `ws import` and `ws remove`: the importer from the command line.
//!
//! Import jobs live in this process, so the command always waits for them;
//! `--progress` adds live progress.
use crate::{cmd_pick, Ctx};
use clap::Args as ClapArgs;
use std::path::PathBuf;
use std::time::Duration;
use ws_import::catalogue::{self, Rows};
use ws_import::{ImportCtx, ImportPlan, JobId, JobState, MetadataEdits, PdfRenderer, SourceKind};
use ws_library::net_policy::NetPolicy;

pub(crate) type Res = Result<(), Box<dyn std::error::Error>>;

#[derive(ClapArgs)]
pub struct ImportArgs {
    /// Folder, zip, PDF, IIIF manifest or collection (URL or file), or a catalogue/viewer page URL.
    source: Option<String>,
    /// Import rows of a CSV/TSV catalogue of IIIF manifests instead (with --rows).
    #[arg(long, conflicts_with = "source")]
    catalogue: Option<PathBuf>,
    /// Rows of the catalogue: `all`, or a comma-separated list of ids (or manifest URLs when
    /// the catalogue has no id column).
    #[arg(long, requires = "catalogue")]
    rows: Option<String>,
    /// Show what would be imported and stop.
    #[arg(long)]
    dry_run: bool,
    /// Title to give the manuscript (default: the one the source states, else its name).
    #[arg(long)]
    title: Option<String>,
    /// Short name for the manuscript's folder and links: lowercase letters, digits and `-`
    /// (default: made from the title).
    #[arg(long)]
    slug: Option<String>,
    /// Import even if the manuscript is already in the library.
    #[arg(long)]
    allow_duplicate: bool,
    /// Show progress while it runs. (The command always waits for the import to finish: it runs
    /// in this process.)
    #[arg(long, alias = "wait")]
    progress: bool,
    /// For a collection: which manuscript to import: its number in the listing, its manifest
    /// URL or label, or `all`. Without it the collection is only listed.
    #[arg(long, value_name = "N|URL|LABEL|all", conflicts_with = "catalogue")]
    pick: Option<String>,
    /// Without a slug, list the imports an earlier run left unfinished (killed, crashed); with
    /// one, continue it: pages already stored are kept and the rest fetched.
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "SLUG", conflicts_with_all = ["source", "catalogue"])]
    resume: Option<String>,
}

#[derive(ClapArgs)]
pub struct RemoveArgs {
    slug: String,
    /// Really remove it (without this, only say what would go).
    #[arg(long)]
    yes: bool,
}

pub(crate) fn import_ctx(ctx: &Ctx) -> Result<ImportCtx, Box<dyn std::error::Error>> {
    let store = ctx.open_store()?;
    let cfg = &ctx.cfg;
    let tiles = ws_tiles::TileCache::new(&cfg.library_dir, cfg.layers_cache_dir(), ws_tiles::DEFAULT_MEMORY_BUDGET);
    let mut ic = ImportCtx::new(store, cfg.library_dir.clone(), tiles, NetPolicy::default());
    ic.iiif_max_px = cfg.import.iiif_max_px;
    ic.pdf_limits = cfg.import.pdf_limits();
    if !cfg.import.pdf_renderer.is_empty() {
        ic.pdf_renderer = Some(PdfRenderer {
            argv: cfg.import.pdf_renderer.clone(),
            timeout: Duration::from_secs(cfg.import.pdf_renderer_timeout_s),
        });
    }
    Ok(ic)
}

fn show(label: &str, v: &Option<String>) {
    println!("  {label:<12}{}", v.as_deref().unwrap_or("-"));
}

pub(crate) fn print_plan(plan: &ImportPlan) {
    let m = &plan.metadata;
    println!("{:?}: {}", plan.kind, plan.input);
    show("title", &m.title);
    show("shelfmark", &m.shelfmark);
    show("institution", &m.institution);
    show("date", &m.date);
    show("licence", &m.licence);
    show("attribution", &m.attribution);
    show("source", &m.source_url);
    show("manifest id", &m.manifest_id);
    if plan.kind.is_importable() {
        let labels: Vec<&str> = plan.pages.iter().take(6).map(|p| p.label.as_str()).collect();
        let more = if plan.pages.len() > labels.len() { ", ..." } else { "" };
        println!("  {:<12}{} ({}{more})", "pages", plan.pages.len(), labels.join(", "));
    } else {
        println!("  {:<12}{}", "lists", plan.collection_entries.len());
        if plan.kind != SourceKind::IiifCollection {
            for e in plan.collection_entries.iter().take(20) {
                println!("    {}  {}", e.label, e.manifest_url);
            }
            if plan.collection_entries.len() > 20 {
                println!("    ... and {} more", plan.collection_entries.len() - 20);
            }
        }
    }
    if let Some(d) = &plan.duplicate_of {
        println!("  already in the library as {d:?} (add --allow-duplicate to import it again)");
    }
    for w in &plan.warnings {
        println!("  warning: {w}");
    }
}

/// Wait for jobs to finish, optionally narrating. Returns the number that did not end `Done`
/// or had failed pages.
pub(crate) fn wait_for(ids: &[JobId], narrate: bool) -> usize {
    let mut last = String::new();
    loop {
        let statuses: Vec<_> = ids.iter().filter_map(|id| ws_import::job(*id)).collect();
        if narrate {
            let line = statuses
                .iter()
                .filter(|s| !s.state.is_finished())
                .map(|s| format!("{} {} {}/{}", s.slug, s.phase, s.done, s.total))
                .collect::<Vec<_>>()
                .join("; ");
            if !line.is_empty() && line != last {
                eprintln!("{line}");
                last = line;
            }
        }
        if statuses.iter().all(|s| s.state.is_finished()) {
            let mut bad = 0;
            for s in &statuses {
                println!("{}: {:?}, {} page(s), {} failed", s.slug, s.state, s.done, s.failed_pages.len());
                for (page, why) in &s.failed_pages {
                    println!("  failed {page}: {why}");
                }
                for w in &s.warnings {
                    println!("  note: {w}");
                }
                if let Some(e) = &s.error {
                    println!("  error: {e}");
                }
                if s.state != JobState::Done || !s.failed_pages.is_empty() {
                    bad += 1;
                }
            }
            return bad;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn import_catalogue(ic: &ImportCtx, file: PathBuf, rows: Option<String>, dry_run: bool, wait: bool) -> Res {
    let cat = catalogue::read(&file)?;
    let rows = rows.ok_or("give --rows <id,id|all>")?;
    let selection = if rows.trim() == "all" {
        Rows::All
    } else {
        Rows::Ids(rows.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
    };
    let chosen = cat.select(&selection);
    println!("{} of {} rows selected ({} columns, manifest column: {})", chosen.len(), cat.rows.len(), cat.columns.len(),
        cat.detected.manifest.map_or("none found".to_string(), |c| cat.columns[c].clone()));
    if dry_run {
        for r in chosen.iter().take(20) {
            println!("  {}  {}", r.label(), r.manifest_url.as_deref().unwrap_or("(no manifest URL)"));
        }
        return Ok(());
    }
    let mut ids = Vec::new();
    let mut refused = 0;
    for (index, result) in catalogue::import_rows(&cat, &selection, ic) {
        match result {
            Ok(id) => ids.push(id),
            Err(e) => {
                refused += 1;
                println!("row {}: not imported: {e}", index + 1);
            }
        }
    }
    let bad = wait_for(&ids, wait);
    if bad + refused > 0 {
        return Err(format!("{refused} row(s) not imported, {bad} job(s) with problems").into());
    }
    Ok(())
}

pub fn import(ctx: &Ctx, a: ImportArgs) -> Res {
    let ic = import_ctx(ctx)?;
    if let Some(slug) = &a.resume {
        return cmd_pick::resume(&ic, slug, a.progress);
    }
    cmd_pick::hint_interrupted(&ic);
    if let Some(file) = a.catalogue {
        return import_catalogue(&ic, file, a.rows, a.dry_run, a.progress);
    }
    let source = a.source.ok_or("give a source to import (or --catalogue <file>)")?;
    let plan = ws_import::preview(&source, &ic.preview_ctx())?;
    print_plan(&plan);
    if a.dry_run {
        return Ok(());
    }
    let edits = MetadataEdits { title: a.title, slug: a.slug, allow_duplicate: a.allow_duplicate, ..Default::default() };
    if plan.kind == SourceKind::IiifCollection {
        return cmd_pick::from_collection(&ic, &plan, a.pick, edits, a.progress);
    }
    if !plan.kind.is_importable() {
        return Err(match plan.kind {
            SourceKind::Catalogue => "that is a catalogue: use --catalogue <file> --rows <id,id|all>".to_string(),
            _ => format!("it lists {} manuscripts: import one by its manifest URL", plan.collection_entries.len()),
        }
        .into());
    }
    let id = match ws_import::start(plan, edits, &ic) {
        Err(ws_import::ImportError::Duplicate(slug)) => {
            return Err(format!("already in the library as {slug:?}; add --allow-duplicate to import it again").into());
        }
        other => other?,
    };
    match wait_for(&[id], a.progress) {
        0 => Ok(()),
        _ => Err("the import had problems (see above); a failed page can be retried by importing again".into()),
    }
}

pub fn remove(ctx: &Ctx, a: RemoveArgs) -> Res {
    let ic = import_ctx(ctx)?;
    if a.yes {
        let r = ws_import::remove(&a.slug, &ic)?;
        println!(
            "removed {}: {} page(s){}; kept {} annotation(s), {} record(s), {} measurement(s) that still point at it",
            r.slug,
            r.pages_removed,
            if r.directory_removed { ", library directory and tiles" } else { "" },
            r.annotations_left,
            r.records_left,
            r.measurements_left
        );
        return Ok(());
    }
    if !ic.store.list_manuscripts()?.iter().any(|m| m.slug == a.slug) {
        return Err(format!("no such manuscript: {}", a.slug).into());
    }
    let refs = ic.store.manuscript_refs(&a.slug)?;
    println!(
        "would remove {}: {} page(s), its library directory and tiles; {} annotation(s), {} record(s), {} measurement(s) would be kept",
        a.slug,
        ic.store.list_pages(&a.slug)?.len(),
        refs.annotations,
        refs.records,
        refs.measurements
    );
    println!("nothing removed; add --yes to do it");
    Ok(())
}

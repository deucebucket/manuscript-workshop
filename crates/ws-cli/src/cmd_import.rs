//! `ws import-iiif` and `ws import-folder`
use crate::Ctx;
use clap::Args as ClapArgs;
use std::path::PathBuf;
use std::time::Instant;
use ws_library::folder::import_folder;
use ws_library::mirror::{import_iiif_with_options, ImportReport, ManifestSource, RetryPolicy};
use ws_library::net_policy::NetPolicy;

#[derive(ClapArgs)]
pub struct IiifArgs {
    /// Short name for the manuscript's folder and links: lowercase letters, digits and `-`.
    #[arg(long)]
    slug: String,
    /// Manifest URL (http/https) or path of a saved manifest file.
    #[arg(long)]
    manifest: String,
    /// Display title; defaults to the slug.
    #[arg(long)]
    title: Option<String>,
}

#[derive(ClapArgs)]
pub struct FolderArgs {
    /// Short name for the manuscript's folder and links: lowercase letters, digits and `-`.
    #[arg(long)]
    slug: String,
    /// Folder of page images (jpg, png or tif).
    #[arg(long)]
    dir: PathBuf,
    /// Title shown in the library.
    #[arg(long)]
    title: String,
}

fn print_report(report: &ImportReport, started: Instant) {
    println!(
        "downloaded {}, skipped {}, failed {} ({:.1}s)",
        report.downloaded,
        report.skipped,
        report.failed.len(),
        started.elapsed().as_secs_f64()
    );
    for (page, reason) in &report.failed {
        println!("failed {page}: {reason}");
    }
}

fn exit_status(report: &ImportReport) -> Result<(), Box<dyn std::error::Error>> {
    match report.failed.len() {
        0 => Ok(()),
        n => Err(format!("{n} page(s) failed; run the import again to retry them").into()),
    }
}

pub fn iiif(ctx: &Ctx, args: IiifArgs) -> Result<(), Box<dyn std::error::Error>> {
    let store = ctx.open_store()?;
    let source = if args.manifest.starts_with("http://") || args.manifest.starts_with("https://") {
        ManifestSource::Url(args.manifest)
    } else {
        ManifestSource::File(PathBuf::from(args.manifest))
    };
    let started = Instant::now();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    // Strict network policy: public hosts only.
    let report = runtime.block_on(import_iiif_with_options(
        &store,
        &ctx.cfg.library_dir,
        &args.slug,
        source,
        NetPolicy::default(),
        RetryPolicy::default(),
        ctx.cfg.import.iiif_max_px,
    ))?;
    if let Some(title) = &args.title {
        // The importer takes the title from the manifest; `--title` overrides it.
        if let Some(mut m) = store.list_manuscripts()?.into_iter().find(|m| m.slug == args.slug) {
            m.title = title.clone();
            store.upsert_manuscript(&m)?;
        }
    }
    print_report(&report, started);
    exit_status(&report)
}

pub fn folder(ctx: &Ctx, args: FolderArgs) -> Result<(), Box<dyn std::error::Error>> {
    let store = ctx.open_store()?;
    let started = Instant::now();
    let report = import_folder(&store, &ctx.cfg.library_dir, &args.slug, &args.title, &args.dir)?;
    print_report(&report, started);
    exit_status(&report)
}

//! `ws import-text`: import a transcription file as a text layer of a manuscript.
use crate::Ctx;
use clap::Args as ClapArgs;
use std::path::PathBuf;
use ws_core::Author;
use ws_texts::{align, import, parse, preview_as, to_layers, Format, MAX_INPUT_BYTES};

#[derive(ClapArgs)]
pub struct Args {
    /// Manuscript slug.
    manuscript: String,
    /// Text file: plain text, TEI, PAGE-XML, ALTO, IVTFF, CSV/TSV or hOCR.
    file: PathBuf,
    /// Layer name (also its label); an existing layer of the same name is replaced page by page.
    #[arg(long, default_value = "imported")]
    layer: String,
    /// Force the format instead of detecting it (plain, tei, page-xml, alto, ivtff, csv, tsv, hocr).
    #[arg(long)]
    format: Option<String>,
    /// Show the preview and write nothing.
    #[arg(long)]
    dry_run: bool,
}

pub fn run(ctx: &Ctx, a: Args) -> Result<(), Box<dyn std::error::Error>> {
    if std::fs::metadata(&a.file)?.len() > MAX_INPUT_BYTES as u64 {
        return Err(format!("{} is larger than {MAX_INPUT_BYTES} bytes", a.file.display()).into());
    }
    let bytes = std::fs::read(&a.file)?;
    let store = ctx.open_store()?;
    if !store.list_manuscripts()?.iter().any(|m| m.slug == a.manuscript) {
        return Err(format!("no manuscript {:?}", a.manuscript).into());
    }
    let pages = store.list_pages(&a.manuscript)?;
    let name = a.file.file_name().and_then(|n| n.to_str());
    let format = match &a.format {
        Some(f) => f.parse::<Format>()?,
        None => ws_texts::detect(&bytes, name),
    };
    let pv = preview_as(&bytes, format, &pages)?;
    println!("format {}: {} page(s), {} line(s); aligned by {:?}: {} matched", pv.format.name(), pv.pages, pv.lines, pv.alignment.method, pv.alignment.matches.len());
    for p in &pv.sample {
        let to = p.matched_to.as_deref().unwrap_or("(no match)");
        println!("  {} -> {to}: {} line(s), {} with a box", p.id.as_deref().unwrap_or("-"), p.lines, p.boxes);
        for s in &p.sample {
            println!("      {s}");
        }
    }
    for w in &pv.warnings {
        println!("warning: {w}");
    }
    if a.dry_run {
        return Ok(());
    }
    if pv.alignment.matches.is_empty() {
        return Err("nothing to import: no page matches".into());
    }
    let parsed = parse(&bytes, format)?;
    let layers = to_layers(&parsed, &align(&parsed, &pages), &pages, &a.layer);
    let author = Author::Agent("import".into());
    let c = import(&store, &a.manuscript, &a.layer, &layers, &author)?;
    println!("layer {}: {} page(s) written, {} unchanged", a.layer, c.written, c.unchanged);
    Ok(())
}

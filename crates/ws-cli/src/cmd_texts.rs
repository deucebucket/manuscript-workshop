//! `ws import-text`: import a transcription file as a text layer of a manuscript.
use crate::Ctx;
use clap::Args as ClapArgs;
use std::path::PathBuf;
use ws_core::Author;
use ws_texts::{align_with, import, parse, preview_as_with, to_layers, AlignOptions, Format, MAX_INPUT_BYTES};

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
    /// How to match the text's pages to the manuscript's: `auto` (labels, image names, or order
    /// when the page counts are equal), `order` (the n-th text page to the n-th manuscript page
    /// from --start), or `map` (only the pairs in --map).
    #[arg(long, default_value = "auto", value_name = "auto|order|map")]
    align: String,
    /// With --align order: the manuscript page the first text page goes to (a page id, a label
    /// such as 12r, or #n for the n-th page). Default: the first page.
    #[arg(long, value_name = "PAGE")]
    start: Option<String>,
    /// A CSV/TSV file of `text page,manuscript page` pairs (`1,f12r`; `#3,f12v` names the 3rd text
    /// page by position). Implies --align map.
    #[arg(long, value_name = "FILE")]
    map: Option<PathBuf>,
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
    let map_text = match &a.map {
        Some(f) => Some(std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?),
        None => None,
    };
    let opts = AlignOptions::from_parts(Some(&a.align), a.start.as_deref(), map_text.as_deref())?;
    let pv = preview_as_with(&bytes, format, &pages, &opts)?;
    println!("format {}: {} page(s), {} line(s); aligned {}: {} matched", pv.format.name(), pv.pages, pv.lines, pv.alignment.how, pv.alignment.matches.len());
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
    if let Some(s) = &pv.suggestion {
        println!("suggestion: {} (--align order --start {})", s.message, s.start);
    }
    if a.dry_run {
        return Ok(());
    }
    if pv.alignment.matches.is_empty() {
        let hint = pv.suggestion.as_ref().map_or(String::new(), |s| format!("; try --align order --start {}", s.start));
        return Err(format!("nothing to import: no page matches{hint}").into());
    }
    let parsed = parse(&bytes, format)?;
    let layers = to_layers(&parsed, &align_with(&parsed, &pages, &opts), &pages, &a.layer);
    let author = Author::Agent("import".into());
    let c = import(&store, &a.manuscript, &a.layer, &layers, &author)?;
    println!("layer {}: {} page(s) written, {} unchanged", a.layer, c.written, c.unchanged);
    Ok(())
}

//! `ws search`: look for manuscripts at the open IIIF aggregators.
use crate::Ctx;
use clap::Args as ClapArgs;
use ws_discover::{Discover, Filters, Query, SourceResult};

#[derive(ClapArgs)]
pub struct Args {
    /// What to look for.
    text: String,
    /// Search only these sources (comma-separated ids, for example `wellcome,loc`) instead of
    /// the `[discover] enabled` list. Known: wellcome, loc, digital-scriptorium, europeana.
    #[arg(long, value_delimiter = ',')]
    source: Vec<String>,
    /// Print the results as JSON.
    #[arg(long)]
    json: bool,
    /// Result page, from 1.
    #[arg(long, default_value_t = 1)]
    page: u32,
    /// Results per source and page.
    #[arg(long, default_value_t = 10)]
    per_page: u32,
    /// Earliest year.
    #[arg(long)]
    from: Option<i32>,
    /// Latest year.
    #[arg(long)]
    to: Option<i32>,
    /// Language, as the sources spell it (for example `latin`).
    #[arg(long)]
    language: Option<String>,
}

/// The lines printed for the sources' answers.
fn render(results: &[SourceResult]) -> String {
    let mut out = String::new();
    for r in results {
        match &r.error {
            Some(e) => out.push_str(&format!("{}: {e}\n", r.name)),
            None => out.push_str(&format!("{}: {} result(s)\n", r.name, r.hits.len())),
        }
        for h in &r.hits {
            out.push_str(&format!("  {}\n", h.title));
            let by = [h.institution.as_deref(), h.shelfmark.as_deref(), h.date.as_deref()];
            let by: Vec<&str> = by.into_iter().flatten().collect();
            if !by.is_empty() {
                out.push_str(&format!("    {}\n", by.join(" | ")));
            }
            out.push_str(&format!("    licence:  {}\n", h.licence.as_deref().unwrap_or("see the source")));
            out.push_str(&format!("    manifest: {}\n", h.manifest_url));
        }
    }
    out
}

pub fn run(ctx: &Ctx, args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let mut cfg = ctx.cfg.discover.clone();
    if !args.source.is_empty() {
        cfg.enabled = args.source.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    let discover = Discover::new(&cfg);
    if !discover.unknown_sources().is_empty() {
        return Err(format!(
            "unknown source(s): {}; known: {}",
            discover.unknown_sources().join(", "),
            ws_discover::sources::ALL.join(", ")
        )
        .into());
    }
    let mut q = Query::new(args.text);
    q.page = args.page;
    q.per_page = args.per_page;
    q.filters = Filters { date_from: args.from, date_to: args.to, language: args.language };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    let results = runtime.block_on(discover.search_all(&q));
    if args.json {
        println!("{}", serde_json::to_string_pretty(&results)?);
    } else {
        print!("{}", render(&results));
    }
    // Every source failing is a failure; a partial answer is not.
    if !results.is_empty() && results.iter().all(|r| r.error.is_some()) {
        return Err("no source answered".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ws_discover::{Hit, SourceError};

    #[test]
    fn render_shows_hits_and_failures() {
        let hit = Hit {
            source: "x".into(),
            title: "Herbal".into(),
            institution: Some("A Library".into()),
            shelfmark: Some("MS 1".into()),
            date: None,
            licence: None,
            thumbnail: None,
            manifest_url: "https://example.org/m".into(),
            landing_url: None,
        };
        let results = vec![
            SourceResult { source: "x".into(), name: "Example".into(), hits: vec![hit], error: None },
            SourceResult { source: "y".into(), name: "Other".into(), hits: vec![], error: Some(SourceError::Unavailable("HTTP 429".into())) },
        ];
        let text = render(&results);
        assert!(text.contains("Example: 1 result(s)"));
        assert!(text.contains("A Library | MS 1"));
        assert!(text.contains("manifest: https://example.org/m"));
        assert!(text.contains("Other: source unavailable: HTTP 429"));
    }
}

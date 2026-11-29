//! What a browser (or an agent) is shown of an import plan: no server paths.
use serde::Serialize;
use ws_import::{CollectionEntry, ImportPlan, Metadata, PageSource, SourceKind};

/// Pages listed in a view; `page_count` says how many there are in all.
pub const VIEW_PAGES: usize = 48;

#[derive(Debug, Serialize)]
pub struct PageView {
    pub label: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// A small version of the page image, when the source is an image link we can resize.
    pub thumb: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PlanView {
    pub kind: SourceKind,
    pub importable: bool,
    pub input: String,
    pub metadata: Metadata,
    pub page_count: usize,
    pub pages: Vec<PageView>,
    pub warnings: Vec<String>,
    pub duplicate_of: Option<String>,
    pub collection_entries: Vec<CollectionEntry>,
}

/// `.../full/<size>/0/default.jpg` rewritten to ask for a 160 px version.
fn thumb(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return None;
    }
    let parts: Vec<&str> = url.split('/').collect();
    let n = parts.len();
    if n >= 5 && parts[n - 4] == "full" && parts[n - 2].parse::<u8>().is_ok() {
        let mut p = parts.clone();
        p[n - 3] = "!160,160";
        return Some(p.join("/"));
    }
    None
}

impl PlanView {
    /// `shown_input` replaces the plan's input (for an upload, its `upload:<id>`).
    pub fn of(plan: &ImportPlan, shown_input: Option<String>) -> PlanView {
        let pages = plan
            .pages
            .iter()
            .take(VIEW_PAGES)
            .map(|p| PageView {
                label: p.label.clone(),
                width: p.width,
                height: p.height,
                thumb: match &p.source {
                    PageSource::Url(u) => thumb(u),
                    _ => None,
                },
            })
            .collect();
        PlanView {
            kind: plan.kind,
            importable: plan.kind.is_importable(),
            input: shown_input.unwrap_or_else(|| plan.input.clone()),
            metadata: plan.metadata.clone(),
            page_count: plan.pages.len(),
            pages,
            warnings: plan.warnings.clone(),
            duplicate_of: plan.duplicate_of.clone(),
            collection_entries: plan.collection_entries.clone(),
        }
    }
}

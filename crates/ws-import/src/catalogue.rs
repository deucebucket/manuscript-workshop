//! CSV and TSV catalogues of IIIF manifests.
//!
//! The manifest column is found by its values; the title, shelfmark,
//! date, licence, institution and id columns by header synonyms.
use crate::error::{ImportError, Result};
use crate::job::{start_with, JobId};
use crate::plan::{ImportCtx, ImportPlan, MetadataEdits, Metadata, SourceKind};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Columns {
    pub manifest: Option<usize>,
    pub title: Option<usize>,
    pub shelfmark: Option<usize>,
    pub date: Option<usize>,
    pub licence: Option<usize>,
    pub institution: Option<usize>,
    pub id: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CatalogueRow {
    /// 0-based position among the data rows.
    pub index: usize,
    pub id: Option<String>,
    pub manifest_url: Option<String>,
    pub title: Option<String>,
    pub shelfmark: Option<String>,
    pub date: Option<String>,
    pub licence: Option<String>,
    pub institution: Option<String>,
    pub cells: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Catalogue {
    pub columns: Vec<String>,
    pub detected: Columns,
    pub rows: Vec<CatalogueRow>,
}

/// Which rows to import.
#[derive(Debug, Clone, PartialEq)]
pub enum Rows {
    All,
    /// Values of the id column (the manifest URL when there is none).
    Ids(Vec<String>),
    Indices(Vec<usize>),
}

fn norm(h: &str) -> String {
    h.trim().trim_start_matches('\u{feff}').to_lowercase().replace([' ', '-'], "_")
}

fn header_col(headers: &[String], names: &[&str]) -> Option<usize> {
    names.iter().find_map(|n| headers.iter().position(|h| h == n))
}

pub(crate) fn looks_like_manifest(cell: &str) -> bool {
    let c = cell.trim().to_ascii_lowercase();
    if !(c.starts_with("http://") || c.starts_with("https://")) {
        return false;
    }
    let path = c.split(['?', '#']).next().unwrap_or("");
    path.ends_with("manifest") || path.ends_with("manifest.json") || path.ends_with("manifest.jsonld") || path.contains("/iiif/")
}

fn detect_delimiter(path: &Path, head: &str) -> u8 {
    if path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("tsv") || e.eq_ignore_ascii_case("tab")) {
        return b'\t';
    }
    let line = head.lines().next().unwrap_or("");
    [b'\t', b';', b','].into_iter().max_by_key(|d| (line.bytes().filter(|b| b == d).count(), *d == b',')).unwrap_or(b',')
}

/// Most data rows a front door reads from one catalogue.
pub const MAX_ROWS: usize = 20_000;

/// Read a catalogue, streaming the records.
pub fn read(path: &Path) -> Result<Catalogue> {
    read_limited(path, usize::MAX)
}

/// Like [`read`], but a catalogue with more than `max_rows` non-empty data
/// rows is refused with an error (never silently cut short).
pub fn read_limited(path: &Path, max_rows: usize) -> Result<Catalogue> {
    let bad = |msg: String| ImportError::Catalogue { path: path.to_path_buf(), msg };
    let mut head = [0u8; 4096];
    let n = std::io::Read::read(&mut std::fs::File::open(path).map_err(crate::error::io_err(path))?, &mut head)
        .map_err(crate::error::io_err(path))?;
    let delimiter = detect_delimiter(path, &String::from_utf8_lossy(&head[..n]));
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .has_headers(true)
        .from_path(path)
        .map_err(|e| bad(e.to_string()))?;
    let columns: Vec<String> =
        rdr.headers().map_err(|e| bad(e.to_string()))?.iter().map(|h| h.trim().trim_start_matches('\u{feff}').to_string()).collect();
    if columns.is_empty() {
        return Err(bad("no header row".into()));
    }
    let mut cells_rows: Vec<Vec<String>> = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| bad(e.to_string()))?;
        if rec.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        if cells_rows.len() >= max_rows {
            return Err(bad(format!("more than {max_rows} rows; split the catalogue")));
        }
        cells_rows.push(rec.iter().map(|c| c.trim().to_string()).collect());
    }
    let headers: Vec<String> = columns.iter().map(|h| norm(h)).collect();
    let detected = Columns {
        manifest: manifest_column(&headers, &cells_rows),
        title: header_col(&headers, &["title", "name", "label"]),
        shelfmark: header_col(&headers, &["shelfmark", "signature", "call_number", "callnumber"]),
        date: header_col(&headers, &["date", "date_start", "year"]),
        licence: header_col(&headers, &["licence", "license", "rights"]),
        institution: header_col(&headers, &["institution", "repository", "holding_institution", "library"]),
        id: header_col(&headers, &["id", "identifier"]),
    };
    let cell = |row: &[String], c: Option<usize>| c.and_then(|i| row.get(i)).filter(|s| !s.is_empty()).cloned();
    let rows = cells_rows
        .into_iter()
        .enumerate()
        .map(|(index, cells)| CatalogueRow {
            index,
            id: cell(&cells, detected.id),
            manifest_url: cell(&cells, detected.manifest).and_then(|u| ws_library::net_policy::remote_http_url(&u)),
            title: cell(&cells, detected.title),
            shelfmark: cell(&cells, detected.shelfmark),
            date: cell(&cells, detected.date),
            licence: cell(&cells, detected.licence),
            institution: cell(&cells, detected.institution),
            cells,
        })
        .collect();
    Ok(Catalogue { columns, detected, rows })
}

/// The column most of whose cells are IIIF manifest URLs.
fn manifest_column(headers: &[String], rows: &[Vec<String>]) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None; // (hits, column)
    for col in 0..headers.len() {
        let (mut hits, mut filled) = (0usize, 0usize);
        for row in rows {
            match row.get(col).map(String::as_str) {
                None | Some("") => {}
                Some(c) => {
                    filled += 1;
                    hits += usize::from(looks_like_manifest(c));
                }
            }
        }
        if hits > 0 && hits * 2 >= filled && best.is_none_or(|(h, _)| hits > h) {
            best = Some((hits, col));
        }
    }
    best.map(|(_, c)| c).or_else(|| header_col(headers, &["manifest", "manifest_url", "iiif_manifest", "iiif"]))
}

impl CatalogueRow {
    /// What the row says about the manuscript, as plan metadata.
    pub fn metadata(&self) -> Metadata {
        Metadata {
            title: self.title.clone(),
            shelfmark: self.shelfmark.clone(),
            institution: self.institution.clone(),
            date: self.date.clone(),
            licence: self.licence.clone(),
            source_url: self.manifest_url.clone(),
            manifest_id: self.manifest_url.clone(),
            attribution: None,
        }
    }

    /// The text that names the row to a person.
    pub fn label(&self) -> String {
        self.title.clone().or_else(|| self.id.clone()).or_else(|| self.manifest_url.clone()).unwrap_or_else(|| format!("row {}", self.index + 1))
    }
}

impl Catalogue {
    /// The rows `selection` names, in file order.
    pub fn select(&self, selection: &Rows) -> Vec<&CatalogueRow> {
        match selection {
            Rows::All => self.rows.iter().collect(),
            Rows::Indices(ix) => self.rows.iter().filter(|r| ix.contains(&r.index)).collect(),
            Rows::Ids(ids) => self
                .rows
                .iter()
                .filter(|r| r.id.as_ref().or(r.manifest_url.as_ref()).is_some_and(|k| ids.iter().any(|i| i == k)))
                .collect(),
        }
    }
}

/// Queue one import job per selected row. A row without a manifest URL, or
/// that duplicates something already imported, gets an `Err` instead of a
/// job. The jobs fetch their manifests themselves, so this returns at once.
pub fn import_rows(cat: &Catalogue, selection: &Rows, ctx: &ImportCtx) -> Vec<(usize, Result<JobId>)> {
    cat.select(selection)
        .into_iter()
        .map(|row| {
            let result = match &row.manifest_url {
                None => Err(ImportError::Refused(format!("{}: the row has no manifest URL", row.label()))),
                Some(url) => {
                    let plan = ImportPlan {
                        kind: SourceKind::IiifManifest,
                        input: url.clone(),
                        metadata: row.metadata(),
                        pages: Vec::new(),
                        warnings: Vec::new(),
                        duplicate_of: None,
                        collection_entries: Vec::new(),
                    };
                    start_with(plan, MetadataEdits::default(), ctx, true)
                }
            };
            (row.index, result)
        })
        .collect()
}

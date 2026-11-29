//! The Catalogue tab: rows of a CSV or TSV catalogue with checkboxes.
use std::path::PathBuf;
use ws_import::catalogue::{Catalogue, CatalogueRow, Rows};

pub struct CatalogueState {
    pub path: PathBuf,
    pub cat: Catalogue,
    /// One flag per row (by position in `cat.rows`).
    pub checked: Vec<bool>,
    pub filter: String,
}

fn haystack(r: &CatalogueRow) -> String {
    [&r.title, &r.shelfmark, &r.institution, &r.date, &r.id, &r.manifest_url]
        .iter()
        .filter_map(|c| c.as_deref())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl CatalogueState {
    pub fn new(path: PathBuf, cat: Catalogue) -> CatalogueState {
        let checked = vec![false; cat.rows.len()];
        CatalogueState { path, cat, checked, filter: String::new() }
    }

    /// Positions (in `cat.rows`) of the rows the filter lets through.
    pub fn visible(&self) -> Vec<usize> {
        let f = self.filter.trim().to_lowercase();
        (0..self.cat.rows.len()).filter(|&i| f.is_empty() || haystack(&self.cat.rows[i]).contains(&f)).collect()
    }

    pub fn has_manifest(&self, i: usize) -> bool {
        self.cat.rows.get(i).is_some_and(|r| r.manifest_url.is_some())
    }

    /// Check every visible row that has a manifest URL.
    pub fn select_all(&mut self) {
        for i in self.visible() {
            if self.has_manifest(i) {
                self.checked[i] = true;
            }
        }
    }

    pub fn select_none(&mut self) {
        self.checked.iter_mut().for_each(|c| *c = false);
    }

    pub fn selected_count(&self) -> usize {
        self.checked.iter().filter(|c| **c).count()
    }

    /// The selection as the importer takes it (row indices, in file order).
    pub fn selection(&self) -> Rows {
        Rows::Indices(self.checked.iter().enumerate().filter(|(_, c)| **c).map(|(i, _)| self.cat.rows[i].index).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ws_import::catalogue::Columns;

    fn row(index: usize, title: &str, manifest: Option<&str>) -> CatalogueRow {
        CatalogueRow {
            index,
            id: None,
            manifest_url: manifest.map(String::from),
            title: Some(title.into()),
            shelfmark: None,
            date: None,
            licence: None,
            institution: None,
            cells: vec![],
        }
    }

    fn state() -> CatalogueState {
        let cat = Catalogue {
            columns: vec![],
            detected: Columns::default(),
            rows: vec![row(0, "Alpha", Some("https://e.org/a/manifest")), row(1, "Beta", None), row(2, "Alpine", Some("https://e.org/c/manifest"))],
        };
        CatalogueState::new(PathBuf::from("c.csv"), cat)
    }

    #[test]
    fn select_all_skips_rows_without_a_manifest() {
        let mut s = state();
        s.select_all();
        assert_eq!(s.checked, vec![true, false, true]);
        assert_eq!(s.selected_count(), 2);
        assert_eq!(s.selection(), Rows::Indices(vec![0, 2]));
        s.select_none();
        assert_eq!(s.selected_count(), 0);
    }

    #[test]
    fn filter_limits_select_all() {
        let mut s = state();
        s.filter = "alp".into();
        assert_eq!(s.visible(), vec![0, 2]);
        s.filter = "alpine".into();
        s.select_all();
        assert_eq!(s.checked, vec![false, false, true]);
        s.filter = "zzz".into();
        assert!(s.visible().is_empty());
    }
}

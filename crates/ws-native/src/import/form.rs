//! The editable preview form: state and pure rules (no UI here).
use std::path::Path;
use ws_import::{CollectionEntry, ImportPlan, MetadataEdits, SourceKind};

/// Page labels listed in the form.
pub const LABELS_SHOWN: usize = 12;

#[derive(Debug, Clone)]
pub struct PreviewForm {
    pub plan: ImportPlan,
    pub title: String,
    pub slug: String,
    pub shelfmark: String,
    pub institution: String,
    pub date: String,
    /// "Import anyway" was chosen for a duplicate.
    pub allow_duplicate: bool,
}

fn text(v: &Option<String>) -> String {
    v.clone().unwrap_or_default()
}

/// `Some(new)` when the edited text differs from the original and is not empty
/// (the importer cannot clear a field, so an empty edit means "keep").
fn changed(edited: &str, original: &Option<String>) -> Option<String> {
    let e = edited.trim();
    (!e.is_empty() && e != original.as_deref().unwrap_or("").trim()).then(|| e.to_string())
}

impl PreviewForm {
    pub fn new(plan: ImportPlan) -> PreviewForm {
        let m = &plan.metadata;
        PreviewForm {
            title: text(&m.title),
            slug: String::new(),
            shelfmark: text(&m.shelfmark),
            institution: text(&m.institution),
            date: text(&m.date),
            allow_duplicate: false,
            plan,
        }
    }

    /// The user's changes to the plan, for `ws_import::start`.
    pub fn edits(&self) -> MetadataEdits {
        let m = &self.plan.metadata;
        MetadataEdits {
            title: changed(&self.title, &m.title),
            slug: Some(self.slug.trim().to_string()).filter(|s| !s.is_empty()),
            shelfmark: changed(&self.shelfmark, &m.shelfmark),
            institution: changed(&self.institution, &m.institution),
            date: changed(&self.date, &m.date),
            licence: None,
            attribution: None,
            allow_duplicate: self.allow_duplicate,
        }
    }

    /// Licence as the source states it; always shown, never edited.
    pub fn licence(&self) -> &str {
        self.plan.metadata.licence.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("not stated by the source")
    }

    pub fn attribution(&self) -> &str {
        self.plan.metadata.attribution.as_deref().filter(|s| !s.trim().is_empty()).unwrap_or("not stated by the source")
    }

    /// Why the typed slug is not acceptable (empty means "choose one for me").
    pub fn slug_problem(&self) -> Option<String> {
        let s = self.slug.trim();
        if s.is_empty() {
            return None;
        }
        ws_library::provenance::Layout::new(Path::new(""), s).err().map(|_| "use lower-case letters, digits and hyphens, not starting with a hyphen".to_string())
    }

    /// A collection or catalogue lists manuscripts to pick from instead of being imported itself.
    pub fn is_pick_list(&self) -> bool {
        !self.plan.kind.is_importable()
    }

    pub fn entries(&self) -> &[CollectionEntry] {
        &self.plan.collection_entries
    }

    pub fn duplicate_of(&self) -> Option<&str> {
        self.plan.duplicate_of.as_deref()
    }

    pub fn first_labels(&self) -> Vec<&str> {
        self.plan.pages.iter().take(LABELS_SHOWN).map(|p| p.label.as_str()).collect()
    }

    pub fn page_count(&self) -> usize {
        self.plan.pages.len()
    }

    pub fn kind_name(&self) -> &'static str {
        match self.plan.kind {
            SourceKind::Folder => "folder of images",
            SourceKind::Zip => "zip of images",
            SourceKind::Pdf => "PDF",
            SourceKind::IiifManifest => "IIIF manifest",
            SourceKind::IiifCollection => "IIIF collection",
            SourceKind::Catalogue => "catalogue",
            SourceKind::WebPage => "web page",
        }
    }

    /// Whether Start is allowed, or the reason it is not.
    pub fn can_start(&self) -> Result<(), String> {
        if self.is_pick_list() {
            return Err("pick one manuscript from the list".into());
        }
        if self.title.trim().is_empty() {
            return Err("give it a title".into());
        }
        if let Some(p) = self.slug_problem() {
            return Err(format!("slug: {p}"));
        }
        if self.duplicate_of().is_some() && !self.allow_duplicate {
            return Err("already in the library: open it or choose Import anyway".into());
        }
        if self.plan.pages.is_empty() && self.plan.kind != SourceKind::IiifManifest {
            return Err("nothing to import".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ws_import::{Metadata, PageSource, PlannedPage};

    fn plan(kind: SourceKind) -> ImportPlan {
        ImportPlan {
            kind,
            input: "in".into(),
            metadata: Metadata {
                title: Some("Original".into()),
                licence: Some("CC0".into()),
                attribution: Some("Someone".into()),
                ..Default::default()
            },
            pages: (1..=20)
                .map(|n| PlannedPage { label: format!("p{n}"), source: PageSource::Url(format!("u{n}")), width: None, height: None, sha256: None, service: None })
                .collect(),
            warnings: vec![],
            duplicate_of: None,
            collection_entries: vec![],
        }
    }

    #[test]
    fn untouched_form_makes_no_edits() {
        let e = PreviewForm::new(plan(SourceKind::Folder)).edits();
        assert_eq!(e, MetadataEdits::default());
    }

    #[test]
    fn only_real_changes_become_edits() {
        let mut f = PreviewForm::new(plan(SourceKind::Folder));
        f.title = "  New title ".into();
        f.date = "1450".into();
        f.shelfmark = "  ".into();
        f.slug = " my-ms ".into();
        let e = f.edits();
        assert_eq!(e.title.as_deref(), Some("New title"));
        assert_eq!(e.date.as_deref(), Some("1450"));
        assert_eq!(e.shelfmark, None);
        assert_eq!(e.slug.as_deref(), Some("my-ms"));
        assert_eq!(e.licence, None, "licence is read-only");
        assert_eq!(e.attribution, None);
    }

    #[test]
    fn licence_and_attribution_are_always_shown() {
        let f = PreviewForm::new(plan(SourceKind::Folder));
        assert_eq!((f.licence(), f.attribution()), ("CC0", "Someone"));
        let mut p = plan(SourceKind::Folder);
        p.metadata.licence = None;
        p.metadata.attribution = Some("  ".into());
        let f = PreviewForm::new(p);
        assert!(f.licence().contains("not stated") && f.attribution().contains("not stated"));
    }

    #[test]
    fn slug_rules() {
        let mut f = PreviewForm::new(plan(SourceKind::Folder));
        assert!(f.slug_problem().is_none());
        for bad in ["Has Space", "-lead", "UPPER", "a/b"] {
            f.slug = bad.into();
            assert!(f.slug_problem().is_some(), "{bad}");
            assert!(f.can_start().is_err());
        }
        f.slug = "ok-1".into();
        assert!(f.slug_problem().is_none() && f.can_start().is_ok());
    }

    #[test]
    fn start_rules() {
        let f = PreviewForm::new(plan(SourceKind::IiifCollection));
        assert!(f.is_pick_list() && f.can_start().is_err());
        let mut f = PreviewForm::new(plan(SourceKind::Zip));
        f.plan.duplicate_of = Some("old".into());
        assert!(f.can_start().unwrap_err().contains("already in the library"));
        f.allow_duplicate = true;
        assert!(f.can_start().is_ok());
        assert!(f.edits().allow_duplicate);
        f.title.clear();
        assert!(f.can_start().is_err());
        let mut empty = PreviewForm::new(plan(SourceKind::Folder));
        empty.plan.pages.clear();
        assert!(empty.can_start().is_err());
    }

    #[test]
    fn label_list_is_capped() {
        let f = PreviewForm::new(plan(SourceKind::Folder));
        assert_eq!(f.first_labels().len(), LABELS_SHOWN);
        assert_eq!(f.page_count(), 20);
    }
}

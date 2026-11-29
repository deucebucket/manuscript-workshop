//! Importing manuscripts picked from a collection listing.
use crate::error::Result;
use crate::job::{start_with, JobId};
use crate::plan::{CollectionEntry, ImportCtx, ImportPlan, Metadata, MetadataEdits, SourceKind};

/// Queue one import job per entry (as listed in an [`ImportPlan`] of a collection). Like
/// [`crate::catalogue::import_rows`], the jobs fetch their manifests themselves, so this returns
/// at once; an entry that duplicates something already imported gets an `Err` instead of a job.
/// The result is `(index into entries, job or why not)`.
pub fn import_entries(entries: &[CollectionEntry], ctx: &ImportCtx) -> Vec<(usize, Result<JobId>)> {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let title = (e.label != e.manifest_url && !e.label.trim().is_empty()).then(|| e.label.clone());
            let plan = ImportPlan {
                kind: SourceKind::IiifManifest,
                input: e.manifest_url.clone(),
                metadata: Metadata { title, source_url: Some(e.manifest_url.clone()), manifest_id: Some(e.manifest_url.clone()), ..Metadata::default() },
                pages: Vec::new(),
                warnings: Vec::new(),
                duplicate_of: None,
                collection_entries: Vec::new(),
            };
            (i, start_with(plan, MetadataEdits::default(), ctx, true))
        })
        .collect()
}

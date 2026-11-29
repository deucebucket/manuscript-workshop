//! The core importer shared by every front door (CLI, HTTP, MCP, apps).
//!
//! Generic and manuscript-agnostic. The flow:
//!
//! 1. [`detect`] says what an input is ([`SourceKind`]).
//! 2. [`preview`] reads it and returns an [`ImportPlan`]: metadata (licence
//!    and attribution included), pages, warnings, an existing duplicate.
//! 3. [`start`] runs the plan as a background job ([`JobId`]); pages appear
//!    in the store as soon as each image is known, tiles are built behind
//!    them, and `import.progress` / `import.done` / `import.failed` events
//!    are appended to the event log. Poll with [`jobs`] / [`job`], stop with
//!    [`cancel`].
//! 4. [`remove`] undoes an import. [`catalogue`] reads CSV/TSV catalogues
//!    and queues one job per row.
//!
//! All network access goes through `ws_library::net_policy`.
//! Jobs live in this process: a short-lived process (the CLI) has to wait
//! for them. Each import also keeps a small journal on disk ([`journal`]), so one that was
//! killed is listed by [`interrupted`] and continued by [`resume`]: pages already stored with
//! the right hash are not fetched again, and half-built tile pyramids are rebuilt.
pub mod catalogue;
mod collection;
mod dedupe;
mod detect;
mod error;
mod fetch;
mod job;
mod journal;
mod loader;
mod manifest;
mod pdf;
pub use pdf::PdfLimits;
mod plan;
mod preview;
mod preview_local;
mod remove;
pub mod resolver;
pub mod robots;
mod run;
mod session;
mod transfer;
mod verify;
pub mod zipguard;

pub use collection::import_entries;
pub use dedupe::find_duplicate;
pub use detect::detect;
pub use error::{ImportError, Result};
pub use fetch::USER_AGENT;
pub use job::{apply_edits, cancel, job, jobs, resume, start, JobId, JobState, JobStatus, WORKERS};
pub use journal::{interrupted, Interrupted};
pub use plan::{
    CollectionEntry, ImportCtx, ImportPlan, Metadata, MetadataEdits, PageSource, PdfRenderer, PlannedPage, PreviewCtx,
    SourceKind,
};
pub use preview::{preview, preview_remote};
pub use ws_library::net_policy::RemoteUrl;
pub use remove::{remove, RemoveReport};
pub use resolver::{HtmlResolver, ManifestResolver};

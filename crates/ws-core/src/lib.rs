//! Core domain types for the manuscript workshop.
mod annotation;
mod author;
mod error;
mod event;
mod ids;
mod manuscript;
mod measurement;
mod region;
mod overlay;
mod records;

pub use annotation::{Annotation, AnnotationKind, NewAnnotation};
pub use author::Author;
pub use error::CoreError;
pub use event::Event;
pub use ids::now_ms;
pub use manuscript::{path_basename, ImageVersion, Manuscript, Page, Source};
pub use measurement::{CountChange, CountData, CountItem, Measurement, MAX_COUNT};
pub use region::{Region, Shape};
pub use overlay::{InfoValue, OverlayItem, OverlayLayer, COLLECTION_OVERLAY, MAX_OVERLAY_ITEMS};
pub use records::{
    check_len, check_opt, check_tags, valid_key, Finding, FindingStatus, LineBox, TextLayer, TextLine, COLLECTION_FINDING, COLLECTION_TEXT,
    MAX_BODY, MAX_SHORT, MAX_TITLE,
};

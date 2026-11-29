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
mod research;

pub use annotation::{Annotation, AnnotationKind, NewAnnotation};
pub use author::Author;
pub use error::CoreError;
pub use event::Event;
pub use ids::now_ms;
pub use manuscript::{ImageVersion, Manuscript, Page, Source};
pub use measurement::{CountChange, CountData, CountItem, Measurement, MAX_COUNT};
pub use region::{Region, Shape};
pub use overlay::{InfoValue, OverlayItem, OverlayLayer, COLLECTION_OVERLAY, MAX_OVERLAY_ITEMS};
pub use research::{
    valid_key, Chart, Figure, Finding, FindingStatus, LineBox, TestDef, TestResult, TextLayer, TextLine, Verdict,
    COLLECTION_FINDING, COLLECTION_TEST, COLLECTION_TEST_RESULT, COLLECTION_TEXT,
};

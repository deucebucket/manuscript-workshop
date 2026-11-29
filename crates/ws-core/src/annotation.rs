use crate::{Author, Region};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationKind {
    Note,
    Footnote,
    Tag,
    Question,
    Finding,
}

/// Input for creating an annotation. Author comes from the credential, not the body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewAnnotation {
    pub manuscript: String,
    pub page: String,
    pub region: Option<Region>,
    pub kind: AnnotationKind,
    pub body: String,
    pub tags: Vec<String>,
    pub parent: Option<i64>,
    /// Filled-in template fields (a JSON object of field key -> value), if any.
    #[serde(default)]
    pub fields: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    pub id: i64,
    pub author: Author,
    pub created_ms: i64,
    pub updated_ms: i64,
    pub status: Option<String>,
    pub manuscript: String,
    pub page: String,
    pub region: Option<Region>,
    pub kind: AnnotationKind,
    pub body: String,
    pub tags: Vec<String>,
    pub parent: Option<i64>,
    #[serde(default)]
    pub fields: Option<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_serializes_lowercase() {
        assert_eq!(serde_json::to_string(&AnnotationKind::Finding).unwrap(), "\"finding\"");
    }
}

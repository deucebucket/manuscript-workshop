use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Source {
    Iiif { manifest_url: String },
    Folder { path: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manuscript {
    pub slug: String,
    pub title: String,
    pub source: Source,
    pub license: Option<String>,
    pub imported_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageVersion {
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub rel_path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub manuscript: String,
    pub page: String,
    pub label: String,
    pub order: u32,
    pub image: ImageVersion,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_serde_tagged() {
        let s = Source::Iiif { manifest_url: "u".into() };
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"type":"iiif","manifest_url":"u"}"#);
    }
}

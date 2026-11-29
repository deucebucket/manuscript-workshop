use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Source {
    Iiif { manifest_url: String },
    /// A folder of images. `path` is relative to the library root when the folder lies inside it,
    /// else the absolute path it was read from on the importing machine (informational only).
    Folder { path: String },
    /// A zip of images; `path` as for `Folder`.
    Zip { path: String },
    /// A PDF; `path` as for `Folder`.
    Pdf { path: String },
    /// One image file, imported as a one-page manuscript; `path` as for `Folder`.
    Image { path: String },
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

use serde::{Deserialize, Serialize};

/// The last component of a local path (either separator), or the text unchanged when it is
/// one already. What a library records and serves of where an import was read from: the name of
/// the folder or file, never the directories above it, which name the account and the machine.
pub fn path_basename(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(trimmed).to_string()
}

/// A manifest address as it is recorded: a URL as it is, a local manifest file by its name.
fn url_or_name(s: &str) -> String {
    let lower = s.get(..8).unwrap_or(s).to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        s.to_string()
    } else {
        path_basename(s)
    }
}

fn url_or_name_ser<S: serde::Serializer>(s: &str, ser: S) -> Result<S::Ok, S::Error> {
    ser.serialize_str(&url_or_name(s))
}

fn url_or_name_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|s| url_or_name(&s))
}

fn name_only<S: serde::Serializer>(path: &str, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&path_basename(path))
}

/// Libraries written before only the name was recorded hold absolute paths: reading strips them.
fn name_only_de<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    String::deserialize(d).map(|p| path_basename(&p))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Source {
    Iiif {
        /// The manifest's URL; for a manifest read from a file, the file's own name.
        #[serde(serialize_with = "url_or_name_ser", deserialize_with = "url_or_name_de")]
        manifest_url: String,
    },
    /// A folder of images. `path` is the folder's own name (not its location): only the last path
    /// component is recorded, written and read, so no directory of the importing machine is
    /// stored or served. Informational only.
    Folder {
        #[serde(serialize_with = "name_only", deserialize_with = "name_only_de")]
        path: String,
    },
    /// A zip of images; `path` as for `Folder`.
    Zip {
        #[serde(serialize_with = "name_only", deserialize_with = "name_only_de")]
        path: String,
    },
    /// A PDF; `path` as for `Folder`.
    Pdf {
        #[serde(serialize_with = "name_only", deserialize_with = "name_only_de")]
        path: String,
    },
    /// One image file, imported as a one-page manuscript; `path` as for `Folder`.
    Image {
        #[serde(serialize_with = "name_only", deserialize_with = "name_only_de")]
        path: String,
    },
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
    fn local_sources_keep_only_their_own_name() {
        assert_eq!(path_basename("/data/someone/books/codex"), "codex");
        assert_eq!(path_basename("/data/someone/books/codex/"), "codex");
        assert_eq!(path_basename("D:\\scans\\scan.pdf"), "scan.pdf");
        assert_eq!(path_basename("incoming"), "incoming");
        let s = Source::Zip { path: "/data/someone/pages.zip".into() };
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"type":"zip","path":"pages.zip"}"#);
        // An old record with a full path reads as the name only.
        let old: Source = serde_json::from_str(r#"{"type":"folder","path":"/data/someone/samples/sample-codex"}"#).unwrap();
        assert_eq!(old, Source::Folder { path: "sample-codex".into() });
        let old: Source = serde_json::from_str(r#"{"type":"iiif","manifest_url":"/data/someone/m.json"}"#).unwrap();
        assert_eq!(old, Source::Iiif { manifest_url: "m.json".into() });
        let url = Source::Iiif { manifest_url: "https://example.org/a/manifest".into() };
        assert_eq!(serde_json::from_str::<Source>(&serde_json::to_string(&url).unwrap()).unwrap(), url);
    }

    #[test]
    fn source_serde_tagged() {
        let s = Source::Iiif { manifest_url: "u".into() };
        assert_eq!(serde_json::to_string(&s).unwrap(), r#"{"type":"iiif","manifest_url":"u"}"#);
    }
}

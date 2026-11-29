use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum IiifError {
    #[error("manifest: {0}")]
    Invalid(String),
}
pub type Result<T> = std::result::Result<T, IiifError>;

/// The IIIF Image API a service speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApiVersion {
    V2,
    V3,
}

/// The IIIF Image API service a manifest names for a canvas's image, with what the manifest says
/// about its limits. `width` x `height` is the canvas size, the size the full image is expected to have.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageService {
    /// The service's base URI, without a trailing slash.
    pub id: String,
    pub version: ApiVersion,
    /// Compliance level 0-2, when the manifest says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_area: Option<u64>,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasImage {
    pub label: String,
    /// The image resource the manifest points at (often a preview rendition); the fallback when
    /// the image service cannot be used.
    pub full_url: String,
    pub width: u32,
    pub height: u32,
    /// The image service behind the resource, when the manifest names one this code can use.
    pub service: Option<ImageService>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedManifest {
    pub title: String,
    pub license: Option<String>,
    pub canvases: Vec<CanvasImage>,
}

/// IIIF label: plain string, array of strings, or a language map `{"none": ["1r"]}`.
fn label_text(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => a.iter().find_map(|x| label_text(Some(x))),
        Value::Object(m) => {
            // v2 language values: {"@value": "..", "@language": ".."}
            if let Some(s) = m.get("@value").and_then(Value::as_str) {
                return Some(s.to_string());
            }
            m.values().find_map(|x| label_text(Some(x)))
        }
        _ => None,
    }
}

fn dim(v: &Value, key: &str) -> Option<u32> {
    v.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// All strings of a JSON string or array of strings, space separated.
fn strings(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a.iter().map(|x| strings(Some(x))).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}

/// The compliance level a profile string or list names ("level2", `.../image/2/level1.json`).
pub(crate) fn level_of(profile: Option<&Value>) -> Option<u8> {
    let text = strings(profile);
    let at = text.find("level")? + "level".len();
    text[at..].chars().next()?.to_digit(10).and_then(|d| u8::try_from(d).ok()).filter(|d| *d <= 2)
}

/// `maxWidth`, `maxHeight` and `maxArea` of a service or `info.json`: top level in v3, in a profile
/// object in v2.
pub(crate) fn limits_of(v: &Value) -> (Option<u32>, Option<u32>, Option<u64>) {
    let mut sources = vec![v];
    if let Some(p) = v.get("profile").and_then(Value::as_array) {
        sources.extend(p.iter().filter(|x| x.is_object()));
    }
    let get = |k: &str| sources.iter().find_map(|s| s.get(k)?.as_u64());
    (get("maxWidth").and_then(|n| u32::try_from(n).ok()), get("maxHeight").and_then(|n| u32::try_from(n).ok()), get("maxArea"))
}

/// The version of an image service or `info.json`, from its type, context or profile. A service of
/// any other API (Image API 1, and anything unlabelled) is not used.
pub(crate) fn version_of(s: &Value) -> Option<ApiVersion> {
    let ty = s.get("type").or_else(|| s.get("@type")).and_then(Value::as_str).unwrap_or("");
    let ctx = strings(s.get("@context"));
    let profile = strings(s.get("profile"));
    if ty == "ImageService3" || ctx.contains("iiif.io/api/image/3") {
        Some(ApiVersion::V3)
    } else if ty == "ImageService2" || ctx.contains("iiif.io/api/image/2") || profile.contains("iiif.io/api/image/2") {
        Some(ApiVersion::V2)
    } else {
        None
    }
}

fn one_service(s: &Value, canvas: (u32, u32)) -> Option<ImageService> {
    let id = s.get("@id").or_else(|| s.get("id"))?.as_str()?.trim().trim_end_matches('/');
    if !(id.starts_with("http://") || id.starts_with("https://")) {
        return None;
    }
    let (max_width, max_height, max_area) = limits_of(s);
    Some(ImageService {
        id: id.to_string(),
        version: version_of(s)?,
        level: level_of(s.get("profile")),
        max_width,
        max_height,
        max_area,
        width: canvas.0,
        height: canvas.1,
    })
}

fn service_of(body: &Value, canvas: (u32, u32)) -> Option<ImageService> {
    match body.get("service")? {
        Value::Array(a) => a.iter().find_map(|s| one_service(s, canvas)),
        s => one_service(s, canvas),
    }
}

fn image_from_body(label: String, body: &Value, canvas: &Value) -> Result<CanvasImage> {
    let full_url = body
        .get("id")
        .or_else(|| body.get("@id"))
        .and_then(Value::as_str)
        .ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: image has no id")))?
        .to_string();
    // The body's own size is that of the rendition it names (a preview); the canvas's is the
    // size of the full image, which is what an image service serves.
    let has_service = service_of(body, (0, 0)).is_some();
    let pick = |key: &str| {
        let (first, second) = if has_service { (canvas, body) } else { (body, canvas) };
        dim(first, key).or_else(|| dim(second, key))
    };
    let width = pick("width").ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: no width")))?;
    let height = pick("height").ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: no height")))?;
    let service = service_of(body, (width, height));
    Ok(CanvasImage { label, full_url, width, height, service })
}

fn license_of(v: &Value) -> Option<String> {
    ["rights", "license"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_str))
        .map(str::to_string)
}

/// Parse an IIIF Presentation v3 (`items[].items[0].items[0].body`) or
/// v2 (`sequences[0].canvases[].images[0].resource`) manifest.
pub fn parse_manifest(v: &Value) -> Result<ParsedManifest> {
    let title = label_text(v.get("label")).unwrap_or_default();
    let license = license_of(v);
    let mut canvases = Vec::new();

    if let Some(items) = v.get("items").and_then(Value::as_array) {
        for (i, canvas) in items.iter().enumerate() {
            let label = label_text(canvas.get("label")).unwrap_or_else(|| format!("{}", i + 1));
            let body = canvas
                .pointer("/items/0/items/0/body")
                .ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: no painting body")))?;
            canvases.push(image_from_body(label, body, canvas)?);
        }
    } else if let Some(cs) = v.pointer("/sequences/0/canvases").and_then(Value::as_array) {
        for (i, canvas) in cs.iter().enumerate() {
            let label = label_text(canvas.get("label")).unwrap_or_else(|| format!("{}", i + 1));
            let body = canvas
                .pointer("/images/0/resource")
                .ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: no image resource")))?;
            canvases.push(image_from_body(label, body, canvas)?);
        }
    } else {
        return Err(IiifError::Invalid("neither v3 items nor v2 sequences found".into()));
    }
    Ok(ParsedManifest { title, license, canvases })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str) -> Value {
        let p = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    #[test]
    fn parses_v3_fixture() {
        let m = parse_manifest(&load("iiif_v3_sample.json")).unwrap();
        assert_eq!(m.title, "Cipher manuscript");
        assert_eq!(m.canvases.len(), 7);
        let c = &m.canvases[0];
        assert_eq!(c.label, "[Front cover]");
        assert_eq!((c.width, c.height), (2931, 3865));
        assert!(c.full_url.ends_with("/full/full/0/default.jpg"));
        assert_eq!(m.canvases[2].label, "1r");
        assert_eq!(m.canvases[6].label, "[Back cover]");
    }

    #[test]
    fn parses_v2_fixture() {
        let m = parse_manifest(&load("iiif_v2_small.json")).unwrap();
        assert_eq!(m.title, "Test Codex");
        assert_eq!(m.license.as_deref(), Some("https://creativecommons.org/publicdomain/mark/1.0/"));
        assert_eq!(m.canvases.len(), 2);
        assert_eq!(m.canvases[0].label, "1r");
        assert_eq!((m.canvases[1].width, m.canvases[1].height), (900, 1100));
        assert!(m.canvases[1].full_url.ends_with("/full/full/0/default.jpg"));
    }

    #[test]
    fn rejects_unknown_shape() {
        assert!(parse_manifest(&serde_json::json!({"label": "x"})).is_err());
    }
}

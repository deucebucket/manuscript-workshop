use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum IiifError {
    #[error("manifest: {0}")]
    Invalid(String),
}
pub type Result<T> = std::result::Result<T, IiifError>;

#[derive(Debug, Clone, PartialEq)]
pub struct CanvasImage {
    pub label: String,
    pub full_url: String,
    pub width: u32,
    pub height: u32,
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

fn image_from_body(label: String, body: &Value, canvas: &Value) -> Result<CanvasImage> {
    let full_url = body
        .get("id")
        .or_else(|| body.get("@id"))
        .and_then(Value::as_str)
        .ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: image has no id")))?
        .to_string();
    let width = dim(body, "width")
        .or_else(|| dim(canvas, "width"))
        .ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: no width")))?;
    let height = dim(body, "height")
        .or_else(|| dim(canvas, "height"))
        .ok_or_else(|| IiifError::Invalid(format!("canvas {label:?}: no height")))?;
    Ok(CanvasImage { label, full_url, width, height })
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

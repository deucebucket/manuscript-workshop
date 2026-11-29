//! Overlay layers: per-page vector drawings (polylines with a stroke width)
//! in the pixel frame of the page image, posted by agents and drawn over the
//! image by the viewer. Generic: the producer decides what the classes mean.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Collection name in the record store.
pub const COLLECTION_OVERLAY: &str = "overlay";

/// Most items one layer may carry.
pub const MAX_OVERLAY_ITEMS: usize = 20_000;
/// Most numbers (3 per point) in one item.
const MAX_ITEM_NUMBERS: usize = 6_000;
/// How far outside the frame a point may lie (strokes touch the border).
const FRAME_TOLERANCE: i64 = 16;
/// Largest stroke width, in pixels.
const MAX_STROKE: i64 = 2_000;
const MAX_LEGEND: usize = 2_000;
const MAX_INFO_KEYS: usize = 32;
const MAX_INFO_TEXT: usize = 200;

/// A value in an item's `info` map: short text, a number or a flag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum InfoValue {
    Text(String),
    Num(f64),
    Flag(bool),
}

/// One drawn thing: a polyline with a width at each point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayItem {
    pub id: String,
    pub class: String,
    /// `x0, y0, w0, x1, y1, w1, ...` in image pixels.
    pub pts: Vec<i64>,
    #[serde(default)]
    pub info: BTreeMap<String, InfoValue>,
}

/// One overlay layer of one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OverlayLayer {
    pub label: String,
    /// The pixel frame the coordinates are in (the page image size).
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub legend: String,
    /// Class -> CSS colour.
    #[serde(default)]
    pub styles: BTreeMap<String, String>,
    pub items: Vec<OverlayItem>,
    /// Which generation of the producer made this layer (e.g. `v2`), so a sync never replaces a newer
    /// one with an older one. Not `version`: that name is the record version in every response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_version: Option<String>,
}

fn text_ok(field: &str, s: &str, max: usize) -> Result<(), String> {
    if s.len() > max {
        return Err(format!("{field} is longer than {max} bytes"));
    }
    if s.contains('\0') {
        return Err(format!("{field} contains a NUL byte"));
    }
    Ok(())
}

/// Named colours accepted (the web side checks the same list).
const COLOUR_NAMES: &[&str] = &[
    "black", "white", "red", "green", "blue", "magenta", "cyan", "yellow", "orange", "purple", "gray", "grey", "brown", "pink",
];

/// A colour that is safe to put in an SVG attribute: `#` plus 3, 4, 6 or 8 hex digits; a name from
/// [`COLOUR_NAMES`]; or `rgb(`/`rgba(`/`hsl(`/`hsla(` holding only digits, spaces, commas, `.`, `%` and `/`.
/// Everything else (`url(`, `var(`, `calc(`, quotes, `;`, `<`) is refused.
fn colour_ok(c: &str) -> bool {
    if let Some(hex) = c.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    let lower = c.to_ascii_lowercase();
    if COLOUR_NAMES.contains(&lower.as_str()) {
        return true;
    }
    for f in ["rgb(", "rgba(", "hsl(", "hsla("] {
        if let Some(rest) = lower.strip_prefix(f) {
            return rest.len() <= 40
                && rest.strip_suffix(')').is_some_and(|a| !a.is_empty() && a.bytes().all(|b| b.is_ascii_digit() || matches!(b, b' ' | b',' | b'.' | b'%' | b'/')));
        }
    }
    false
}

impl OverlayLayer {
    pub fn validate(&self) -> Result<(), String> {
        if self.label.trim().is_empty() {
            return Err("label must not be empty".into());
        }
        text_ok("label", &self.label, 120)?;
        text_ok("legend", &self.legend, MAX_LEGEND)?;
        if self.width == 0 || self.height == 0 || self.width > 100_000 || self.height > 100_000 {
            return Err("width and height must be 1-100000".into());
        }
        if let Some(v) = &self.source_version {
            if v.is_empty() || v.len() > 32 || !v.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-') {
                return Err("source_version must be 1-32 of A-Z a-z 0-9 . _ -".into());
            }
        }
        if self.styles.len() > 32 {
            return Err("at most 32 styles".into());
        }
        for (k, v) in &self.styles {
            text_ok("style class", k, 64)?;
            if !colour_ok(v) {
                return Err(format!("style {k:?}: colour {v:?} is not a plain CSS colour"));
            }
        }
        if self.items.len() > MAX_OVERLAY_ITEMS {
            return Err(format!("at most {MAX_OVERLAY_ITEMS} items"));
        }
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let mut seen = std::collections::HashSet::with_capacity(self.items.len());
        for it in &self.items {
            if it.id.is_empty() {
                return Err("item id must not be empty".into());
            }
            text_ok("item id", &it.id, 64)?;
            text_ok("item class", &it.class, 64)?;
            if !seen.insert(it.id.as_str()) {
                return Err(format!("duplicate item id {:?}", it.id));
            }
            if it.pts.len() < 6 || it.pts.len() % 3 != 0 {
                return Err(format!("item {}: pts must be x,y,w triples with at least 2 points", it.id));
            }
            if it.pts.len() > MAX_ITEM_NUMBERS {
                return Err(format!("item {}: at most {} points", it.id, MAX_ITEM_NUMBERS / 3));
            }
            for p in it.pts.chunks_exact(3) {
                let (x, y, sw) = (p[0], p[1], p[2]);
                if x < -FRAME_TOLERANCE || x > w + FRAME_TOLERANCE || y < -FRAME_TOLERANCE || y > h + FRAME_TOLERANCE {
                    return Err(format!("item {}: point ({x}, {y}) is outside the {w}x{h} frame", it.id));
                }
                if !(0..=MAX_STROKE).contains(&sw) {
                    return Err(format!("item {}: stroke width {sw} is outside 0-{MAX_STROKE}", it.id));
                }
            }
            if it.info.len() > MAX_INFO_KEYS {
                return Err(format!("item {}: at most {MAX_INFO_KEYS} info fields", it.id));
            }
            for (k, v) in &it.info {
                text_ok("info key", k, 64)?;
                match v {
                    InfoValue::Text(s) => text_ok("info value", s, MAX_INFO_TEXT)?,
                    InfoValue::Num(n) if !n.is_finite() => return Err(format!("item {}: info {k} is not finite", it.id)),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Record key: one layer per (layer, page).
    pub fn key(layer: &str, page: &str) -> String {
        format!("{layer}@{page}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn layer(v: serde_json::Value) -> Result<OverlayLayer, String> {
        let l: OverlayLayer = serde_json::from_value(v).map_err(|e| e.to_string())?;
        l.validate()?;
        Ok(l)
    }

    fn base() -> serde_json::Value {
        json!({"label": "Ink trace", "width": 100, "height": 200, "legend": "l",
               "styles": {"text": "#d0302f", "other": "rgb(1, 2, 3)"},
               "items": [{"id": "a", "class": "text", "pts": [1, 2, 3, 50, 60, 4], "info": {"line": "10", "conf": 0.8, "ok": true}}]})
    }

    #[test]
    fn accepts_a_good_layer() {
        let l = layer(base()).unwrap();
        assert_eq!(l.items[0].info.len(), 3);
        assert_eq!(OverlayLayer::key("ink", "f1r"), "ink@f1r");
    }

    #[test]
    fn source_version_is_optional_and_checked() {
        assert_eq!(layer(base()).unwrap().source_version, None);
        let mut v = base();
        v["source_version"] = json!("v2");
        let l = layer(v.clone()).unwrap();
        assert_eq!(l.source_version.as_deref(), Some("v2"));
        assert_eq!(serde_json::to_value(&l).unwrap()["source_version"], json!("v2"));
        v["source_version"] = json!("v2 <script>");
        assert!(layer(v.clone()).is_err());
        v["source_version"] = json!("");
        assert!(layer(v).is_err());
        assert!(serde_json::to_value(layer(base()).unwrap()).unwrap().get("source_version").is_none());
    }

    #[test]
    fn rejects_bad_frames_points_and_ids() {
        let mut v = base();
        v["width"] = json!(0);
        assert!(layer(v).is_err());
        let mut v = base();
        v["items"][0]["pts"] = json!([1, 2, 3, 4, 5]); // not a multiple of 3
        assert!(layer(v).is_err());
        let mut v = base();
        v["items"][0]["pts"] = json!([1, 2, 3]); // one point
        assert!(layer(v).is_err());
        let mut v = base();
        v["items"][0]["pts"] = json!([1, 2, 3, 150, 5, 3]); // x outside 100 (+tolerance)
        assert!(layer(v).unwrap_err().contains("outside"));
        let mut v = base();
        v["items"][0]["pts"] = json!([-10, 2, 3, 110, 5, 3]); // inside tolerance
        assert!(layer(v).is_ok());
        let mut v = base();
        let dup = v["items"][0].clone();
        v["items"].as_array_mut().unwrap().push(dup);
        assert!(layer(v).unwrap_err().contains("duplicate"));
        let mut v = base();
        v["items"][0]["pts"] = json!([1, 2, -1, 4, 5, 3]); // negative width
        assert!(layer(v).is_err());
    }

    #[test]
    fn rejects_unknown_keys_bad_colours_and_long_info() {
        let mut v = base();
        v["extra"] = json!(1);
        assert!(layer(v).is_err());
        let mut v = base();
        v["items"][0]["extra"] = json!(1);
        assert!(layer(v).is_err());
        let mut v = base();
        v["styles"]["text"] = json!("red\"/><script>");
        assert!(layer(v).is_err());
        let mut v = base();
        v["items"][0]["info"]["note"] = json!("x".repeat(201));
        assert!(layer(v).is_err());
        let mut v = base();
        v["items"][0]["pts"] = json!([1.5, 2, 3, 4, 5, 3]); // pixel ints only
        assert!(layer(v).is_err());
        let mut v = base();
        v["legend"] = json!("x".repeat(2001));
        assert!(layer(v).is_err());
    }

    #[test]
    fn colour_grammar_is_strict() {
        for ok in ["#d0302f", "#fff", "#ffff", "#d0302fcc", "red", "Magenta", "rgb(1, 2, 3)", "rgba(1,2,3,0.5)", "hsl(10 50% 50% / 0.5)"] {
            assert!(colour_ok(ok), "{ok}");
        }
        for bad in [
            "url(//x)", "url(//evil.example/x)", "var(--a)", "calc(1+1)", "expression(1)", "red;fill:url(#a)", "red\"", "red'", "<red>",
            "#ff", "#fffff", "#ggg", "rgb(var(--a))", "rgb(1,2,3);", "rgb(url(x))", "rgb()", "notacolour", "currentcolor", "", "red ", "rgb(1,2,3",
        ] {
            assert!(!colour_ok(bad), "{bad}");
        }
    }

    #[test]
    fn caps_the_item_count() {
        let mut v = base();
        let items: Vec<_> = (0..=MAX_OVERLAY_ITEMS).map(|i| json!({"id": format!("i{i}"), "class": "t", "pts": [1, 2, 3, 4, 5, 3]})).collect();
        v["items"] = json!(items);
        assert!(layer(v).unwrap_err().contains("at most"));
    }
}

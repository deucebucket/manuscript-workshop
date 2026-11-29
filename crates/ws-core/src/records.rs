//! Records: findings and page text layers. Stored as versioned JSON records; these types are the schema the
//! API checks before anything is written.
use crate::Region;
use serde::{Deserialize, Serialize};

/// Collection names in the record store.
pub const COLLECTION_FINDING: &str = "finding";
pub const COLLECTION_TEXT: &str = "text";

/// Longest title or name of a record.
pub const MAX_TITLE: usize = 300;
/// Longest Markdown body of a record.
pub const MAX_BODY: usize = 60_000;
/// Longest short field (a source path or URL).
pub const MAX_SHORT: usize = 2_000;
const MAX_TAGS: usize = 32;
const MAX_LINES: usize = 2_000;
const MAX_GLYPHS_PER_LINE: usize = 1_000;
const MAX_GLYPHS_PER_LAYER: usize = 120_000;
const MAX_FLAGS: usize = 8;

/// A record key or layer name: 1-128 of `A-Z a-z 0-9 . _ : -`.
pub fn valid_key(k: &str) -> bool {
    (1..=128).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// `s` is at most `max` bytes and has no NUL byte.
pub fn check_len(field: &str, s: &str, max: usize) -> Result<(), String> {
    if s.len() > max {
        return Err(format!("{field} is longer than {max} bytes"));
    }
    if s.contains('\0') {
        return Err(format!("{field} contains a NUL byte"));
    }
    Ok(())
}

/// At most 32 tags, each 1-64 bytes, not blank.
pub fn check_tags(tags: &[String]) -> Result<(), String> {
    if tags.len() > MAX_TAGS {
        return Err(format!("at most {MAX_TAGS} tags"));
    }
    for t in tags {
        if t.trim().is_empty() || t.len() > 64 || t.contains('\0') {
            return Err(format!("bad tag {t:?}"));
        }
    }
    Ok(())
}

/// [`check_len`] for an optional field.
pub fn check_opt(field: &str, s: &Option<String>, max: usize) -> Result<(), String> {
    s.as_deref().map_or(Ok(()), |s| check_len(field, s, max))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingStatus {
    Supported,
    NotSupported,
    OpenLead,
    Mixed,
    Info,
}

/// A finding on a manuscript or one of its pages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub title: String,
    /// Markdown.
    #[serde(default)]
    pub body: String,
    /// Where it comes from: a repository path or a URL.
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub status: FindingStatus,
    /// Batch label: free text (up to 64 bytes) that groups findings written together. Both
    /// clients show it as "batch …". Stored as `round` for compatibility; `batch` is accepted too.
    #[serde(default, alias = "batch")]
    pub round: Option<String>,
    /// Optional area on the page image; needs a page.
    #[serde(default)]
    pub region: Option<Region>,
}

impl Finding {
    pub fn validate(&self) -> Result<(), String> {
        if self.title.trim().is_empty() {
            return Err("title must not be empty".into());
        }
        check_len("title", &self.title, MAX_TITLE)?;
        check_len("body", &self.body, MAX_BODY)?;
        check_opt("source", &self.source, MAX_SHORT)?;
        check_opt("round", &self.round, 64)?;
        check_tags(&self.tags)?;
        if let Some(r) = &self.region {
            r.validate().map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// A box in coordinates normalized to the page image.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One reading unit of a line (a glyph, or a space) with the reader's confidence in it. Used by
/// machine readings; hand transcriptions leave `glyphs` out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glyph {
    /// The unit as written in the layer's own notation.
    pub t: String,
    /// 0..1; absent when unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conf: Option<f32>,
    /// Where it is on the page image (fractions), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#box: Option<LineBox>,
    /// Optional short per-unit flags (for example `missed`, `no-ink`, `disagrees-all`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub f: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextLine {
    /// Line label, e.g. `3` or `P.3`.
    pub n: String,
    pub text: String,
    #[serde(default)]
    pub r#box: Option<LineBox>,
    /// Optional per-unit confidences, in reading order. Their `t` joined should equal `text`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glyphs: Option<Vec<Glyph>>,
    /// Optional mean confidence of the line, 0..1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conf: Option<f32>,
    /// Optional short labels the viewer shows with the line (for example `seen-in-training`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<String>,
}

/// One transcription layer of one page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextLayer {
    pub label: String,
    /// Render with the manuscript's font.
    #[serde(default)]
    pub font: bool,
    /// Optional plain-language caveat shown with the layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub lines: Vec<TextLine>,
}

fn box_ok(b: &LineBox) -> bool {
    let unit = |v: f64| (0.0..=1.0).contains(&v);
    unit(b.x) && unit(b.y) && unit(b.w) && unit(b.h) && b.x + b.w <= 1.0 + 1e-9 && b.y + b.h <= 1.0 + 1e-9
}

fn conf_ok(c: f32) -> bool {
    c.is_finite() && (0.0..=1.0).contains(&c)
}

impl TextLayer {
    pub fn validate(&self) -> Result<(), String> {
        if self.label.trim().is_empty() {
            return Err("label must not be empty".into());
        }
        check_len("label", &self.label, 120)?;
        if self.lines.len() > MAX_LINES {
            return Err(format!("at most {MAX_LINES} lines"));
        }
        check_opt("note", &self.note, MAX_SHORT)?;
        let mut total_glyphs = 0usize;
        for l in &self.lines {
            check_len("line n", &l.n, 64)?;
            check_len("line text", &l.text, 4_000)?;
            if let Some(b) = &l.r#box {
                if !box_ok(b) {
                    return Err(format!("line {} box is outside the page", l.n));
                }
                // a line box has an area (a zero box cannot be drawn over the image or clicked)
                if b.w <= 0.0 || b.h <= 0.0 {
                    return Err(format!("line {} box has no width or height", l.n));
                }
            }
            if l.conf.is_some_and(|c| !conf_ok(c)) {
                return Err(format!("line {} conf must be between 0 and 1", l.n));
            }
            if l.flags.len() > MAX_FLAGS {
                return Err(format!("line {}: at most {MAX_FLAGS} flags", l.n));
            }
            for f in &l.flags {
                if f.trim().is_empty() || f.len() > 64 || f.contains('\0') {
                    return Err(format!("line {}: bad flag {f:?}", l.n));
                }
            }
            if let Some(gs) = &l.glyphs {
                if gs.len() > MAX_GLYPHS_PER_LINE {
                    return Err(format!("line {}: at most {MAX_GLYPHS_PER_LINE} glyphs", l.n));
                }
                total_glyphs += gs.len();
                for g in gs {
                    check_len("glyph t", &g.t, 32)?;
                    if g.conf.is_some_and(|c| !conf_ok(c)) {
                        return Err(format!("line {}: glyph conf must be between 0 and 1", l.n));
                    }
                    if g.r#box.as_ref().is_some_and(|b| !box_ok(b)) {
                        return Err(format!("line {}: glyph box is outside the page", l.n));
                    }
                    if g.f.len() > MAX_FLAGS || g.f.iter().any(|f| f.trim().is_empty() || f.len() > 32 || f.contains('\0')) {
                        return Err(format!("line {}: glyph flags are at most {MAX_FLAGS} short labels", l.n));
                    }
                }
            }
        }
        if total_glyphs > MAX_GLYPHS_PER_LAYER {
            return Err(format!("at most {MAX_GLYPHS_PER_LAYER} glyphs per layer"));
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

    #[test]
    fn keys_are_restricted() {
        assert!(valid_key("batch-3:leafcount:p12"));
        assert!(valid_key("a.b_c"));
        for bad in ["", "a b", "a/b", "../x", &"x".repeat(129)] {
            assert!(!valid_key(bad), "{bad}");
        }
    }

    #[test]
    fn finding_schema() {
        let f: Finding = serde_json::from_value(json!({"title": "t", "status": "open_lead", "tags": ["x"]})).unwrap();
        assert!(f.validate().is_ok());
        assert!(serde_json::from_value::<Finding>(json!({"title": "t", "status": "maybe"})).is_err());
        assert!(serde_json::from_value::<Finding>(json!({"title": "t", "status": "info", "author": "x"})).is_err());
        let empty: Finding = serde_json::from_value(json!({"title": " ", "status": "info"})).unwrap();
        assert!(empty.validate().is_err());
    }

    #[test]
    fn text_layer_boxes_stay_on_the_page() {
        let ok: TextLayer = serde_json::from_value(json!({"label": "Diplomatic", "lines": [
            {"n": "1", "text": "lorem ipsum", "box": {"x": 0.1, "y": 0.1, "w": 0.8, "h": 0.05}},
            {"n": "2", "text": "ar"}
        ]})).unwrap();
        assert!(ok.validate().is_ok());
        let off: TextLayer = serde_json::from_value(json!({"label": "Diplomatic", "lines": [
            {"n": "1", "text": "x", "box": {"x": 0.5, "y": 0.1, "w": 0.8, "h": 0.05}}
        ]})).unwrap();
        assert!(off.validate().is_err());
        for (w, h) in [(0.0, 0.05), (0.5, 0.0), (0.0, 0.0)] {
            let zero: TextLayer = serde_json::from_value(json!({"label": "D", "lines": [{"n": "1", "text": "x", "box": {"x": 0.1, "y": 0.1, "w": w, "h": h}}]})).unwrap();
            assert!(zero.validate().is_err(), "a box of {w} x {h} has no area");
        }
    }

    #[test]
    fn glyph_confidences_are_optional_and_bounded() {
        let ok: TextLayer = serde_json::from_value(json!({"label": "M", "note": "machine", "lines": [
            {"n": "1", "text": "ch o", "conf": 0.9, "flags": ["seen-in-training"],
             "glyphs": [{"t": "ch", "conf": 0.9}, {"t": " "}, {"t": "o", "conf": 0.5, "box": {"x": 0.1, "y": 0.1, "w": 0.01, "h": 0.02}}]}
        ]})).unwrap();
        assert!(ok.validate().is_ok());
        // Old payloads serialize as they did: no new keys appear.
        let old: TextLayer = serde_json::from_value(json!({"label": "Diplomatic", "lines": [{"n": "1", "text": "x"}]})).unwrap();
        assert_eq!(serde_json::to_value(&old).unwrap(), json!({"label": "Diplomatic", "font": false, "lines": [{"n": "1", "text": "x", "box": null}]}));
        for bad in [
            json!({"n": "1", "text": "x", "conf": 1.5}),
            json!({"n": "1", "text": "x", "glyphs": [{"t": "x", "conf": -0.1}]}),
            json!({"n": "1", "text": "x", "glyphs": [{"t": "x", "box": {"x": 0.9, "y": 0.1, "w": 0.5, "h": 0.1}}]}),
            json!({"n": "1", "text": "x", "flags": [""]}),
            json!({"n": "1", "text": "x", "flags": ["a","b","c","d","e","f","g","h","i"]}),
            json!({"n": "1", "text": "x", "glyphs": (0..1001).map(|_| json!({"t": "x"})).collect::<Vec<_>>()}),
        ] {
            let l: TextLayer = serde_json::from_value(json!({"label": "M", "lines": [bad.clone()]})).unwrap();
            assert!(l.validate().is_err(), "{bad}");
        }
        assert!(serde_json::from_value::<TextLayer>(json!({"label": "M", "lines": [{"n": "1", "text": "x", "glyphs": [{"t": "x", "extra": 1}]}]})).is_err());
    }

    #[test]
    fn glyph_flags_are_optional_short_labels() {
        let ok: TextLayer = serde_json::from_value(json!({"label": "Ink", "font": true, "lines": [
            {"n": "1", "text": "ok", "glyphs": [{"t": "o", "conf": 0.4, "f": ["missed", "disagrees-all"]}, {"t": "k"}]}
        ]})).unwrap();
        assert!(ok.validate().is_ok());
        // A glyph without flags serializes without the key (old payloads unchanged).
        let v = serde_json::to_value(&ok).unwrap();
        assert_eq!(v["lines"][0]["glyphs"][1], json!({"t": "k"}));
        assert_eq!(v["lines"][0]["glyphs"][0]["f"], json!(["missed", "disagrees-all"]));
        for bad in [json!([""]), json!(["x".repeat(33)]), json!((0..9).map(|i| format!("f{i}")).collect::<Vec<_>>())] {
            let l: TextLayer = serde_json::from_value(json!({"label": "Ink", "lines": [{"n": "1", "text": "o", "glyphs": [{"t": "o", "f": bad.clone()}]}]})).unwrap();
            assert!(l.validate().is_err(), "{bad}");
        }
    }
}

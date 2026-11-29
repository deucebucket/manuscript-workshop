use crate::CoreError;
use serde::{Deserialize, Serialize};

/// Geometry in coordinates normalized to [0,1].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Shape {
    Point { x: f64, y: f64 },
    Rect { x: f64, y: f64, w: f64, h: f64 },
    Polygon { pts: Vec<[f64; 2]> },
}

/// A shape on a specific immutable image version (sha256 hex of original bytes).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub image: String,
    pub shape: Shape,
}

fn unit(v: f64) -> bool {
    (0.0..=1.0).contains(&v)
}

impl Region {
    pub fn validate(&self) -> Result<(), CoreError> {
        let bad = |m: &str| Err(CoreError::InvalidRegion(m.to_string()));
        match &self.shape {
            Shape::Point { x, y } => {
                if !(unit(*x) && unit(*y)) { return bad("point out of [0,1]"); }
            }
            Shape::Rect { x, y, w, h } => {
                if !(unit(*x) && unit(*y) && unit(*w) && unit(*h)) {
                    return bad("rect value out of [0,1]");
                }
                if x + w > 1.0 || y + h > 1.0 { return bad("rect exceeds image bounds"); }
            }
            Shape::Polygon { pts } => {
                if pts.len() < 3 { return bad("polygon needs at least 3 points"); }
                if pts.iter().any(|p| !(unit(p[0]) && unit(p[1]))) {
                    return bad("polygon point out of [0,1]");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(shape: Shape) -> Region {
        Region { image: "ab".into(), shape }
    }

    #[test]
    fn region_rejects_out_of_range() {
        assert!(r(Shape::Rect { x: 1.2, y: 0.0, w: 0.1, h: 0.1 }).validate().is_err());
        assert!(r(Shape::Rect { x: 0.5, y: 0.0, w: 0.6, h: 0.1 }).validate().is_err());
        assert!(r(Shape::Polygon { pts: vec![[0.0, 0.0], [1.0, 1.0]] }).validate().is_err());
        assert!(r(Shape::Polygon { pts: vec![[0.0, 0.0], [1.0, 1.0], [2.0, 0.0]] }).validate().is_err());
        assert!(r(Shape::Point { x: 0.0, y: 1.0 }).validate().is_ok());
        assert!(r(Shape::Point { x: f64::NAN, y: 0.5 }).validate().is_err());
        assert!(r(Shape::Rect { x: 0.1, y: 0.1, w: 0.5, h: 0.5 }).validate().is_ok());
    }

    #[test]
    fn shape_serde_tagged() {
        let j = serde_json::to_string(&Shape::Point { x: 0.5, y: 0.25 }).unwrap();
        assert_eq!(j, r#"{"type":"point","x":0.5,"y":0.25}"#);
    }
}

use crate::Author;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Largest value a count may take; a typo guard, not a limit on what can be counted.
pub const MAX_COUNT: i64 = 1_000_000;

/// The latest recorded value of one measurement field on one page.
/// `value` is `None` when the field was explicitly cleared. `data` holds
/// the detail of a richer entry (see [`CountData`]); `value` is then its total.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Measurement {
    pub manuscript: String,
    pub page: String,
    pub field: String,
    pub value: Option<i64>,
    pub note: Option<String>,
    pub author: Author,
    pub ts_ms: i64,
    #[serde(default)]
    pub data: Option<Value>,
}

/// One requested change. `note: None` keeps the field's current note;
/// `Some("")` clears it. `data` replaces the detail (None = plain number).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CountChange {
    pub field: String,
    pub value: Option<i64>,
    pub note: Option<String>,
    #[serde(default)]
    pub data: Option<Value>,
}

/// One counted sub-item, e.g. one vine of a plant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CountItem {
    #[serde(default)]
    pub label: Option<String>,
    pub value: i64,
}

/// The detail of a richer count entry, as stored in `Measurement::data`:
/// `{"items": [{"label": "left vine", "value": 6}, ...]}` (total = sum) or
/// `{"sequence": ["y", "g", "y"]}` (total = length).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum CountData {
    Items(Vec<CountItem>),
    Sequence(Vec<String>),
}

impl CountData {
    /// Check limits; the total the entry stands for.
    pub fn validate(&self) -> Result<i64, String> {
        match self {
            CountData::Items(items) => {
                if items.is_empty() || items.len() > 200 {
                    return Err("items: 1-200 sub-items".into());
                }
                let mut total = 0i64;
                for it in items {
                    if !(0..=MAX_COUNT).contains(&it.value) {
                        return Err(format!("items: each value must be between 0 and {MAX_COUNT}"));
                    }
                    if it.label.as_ref().is_some_and(|l| l.len() > 64 || l.contains('\0')) {
                        return Err("items: labels are at most 64 bytes".into());
                    }
                    total += it.value;
                }
                Ok(total.min(MAX_COUNT))
            }
            CountData::Sequence(seq) => {
                if seq.is_empty() || seq.len() > 500 {
                    return Err("sequence: 1-500 entries".into());
                }
                if seq.iter().any(|s| s.trim().is_empty() || s.len() > 32 || s.contains('\0')) {
                    return Err("sequence: entries are 1-32 bytes".into());
                }
                Ok(seq.len() as i64)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn count_data_shapes_and_totals() {
        let items: CountData = serde_json::from_value(json!({"items": [{"label": "left vine", "value": 6}, {"value": 12}]})).unwrap();
        assert_eq!(items.validate(), Ok(18));
        let seq: CountData = serde_json::from_value(json!({"sequence": ["y", "g", "y"]})).unwrap();
        assert_eq!(seq.validate(), Ok(3));
        assert!(serde_json::from_value::<CountData>(json!({"items": [{"value": -1}]})).unwrap().validate().is_err());
        assert!(serde_json::from_value::<CountData>(json!({"sequence": []})).unwrap().validate().is_err());
        assert!(serde_json::from_value::<CountData>(json!({"other": 1})).is_err());
    }
}

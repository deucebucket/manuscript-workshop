use crate::Author;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub seq: i64,
    pub ts_ms: i64,
    pub author: Author,
    pub kind: String,
    pub payload: serde_json::Value,
}

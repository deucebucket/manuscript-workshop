use crate::CoreError;
use serde::{Deserialize, Serialize};
use std::{fmt, str::FromStr};

/// Who wrote something. Serializes as `reader` (a person), `agent:<n>` or `model:<n>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Author {
    User(String),
    Agent(String),
    Model(String),
}

impl fmt::Display for Author {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Author::User(n) => write!(f, "{n}"),
            Author::Agent(n) => write!(f, "agent:{n}"),
            Author::Model(n) => write!(f, "model:{n}"),
        }
    }
}

impl FromStr for Author {
    type Err = CoreError;
    fn from_str(s: &str) -> Result<Self, CoreError> {
        let bad = || CoreError::InvalidAuthor(s.to_string());
        if let Some(n) = s.strip_prefix("agent:") {
            if n.is_empty() { return Err(bad()); }
            Ok(Author::Agent(n.to_string()))
        } else if let Some(n) = s.strip_prefix("model:") {
            if n.is_empty() { return Err(bad()); }
            Ok(Author::Model(n.to_string()))
        } else if s.is_empty() || s.contains(':') {
            Err(bad())
        } else {
            Ok(Author::User(s.to_string()))
        }
    }
}

impl Serialize for Author {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Author {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn author_roundtrip() {
        let a = "agent:claude-code".parse::<Author>().unwrap();
        assert_eq!(a, Author::Agent("claude-code".into()));
        assert_eq!(a.to_string(), "agent:claude-code");
        assert_eq!("alice".parse::<Author>().unwrap(), Author::User("alice".into()));
        assert_eq!("model:gemma".parse::<Author>().unwrap().to_string(), "model:gemma");
        assert!("model:".parse::<Author>().is_err());
        assert!("".parse::<Author>().is_err());
    }

    #[test]
    fn author_serde_is_string() {
        let a = Author::Agent("x".into());
        let j = serde_json::to_string(&a).unwrap();
        assert_eq!(j, "\"agent:x\"");
        assert_eq!(serde_json::from_str::<Author>(&j).unwrap(), a);
    }
}

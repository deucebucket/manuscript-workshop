use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum CoreError {
    #[error("invalid author: {0}")]
    InvalidAuthor(String),
    #[error("invalid region: {0}")]
    InvalidRegion(String),
}

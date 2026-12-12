//! Error handling shared by the CLI, TUI, storage and import/export layers.

use std::path::PathBuf;

/// Errors that can be shown to a user without panicking.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("could not parse JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("could not parse TOML: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("could not parse XML: {0}")]
    Xml(#[from] roxmltree::Error),

    #[error("{0}")]
    Message(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("invalid data: {0}")]
    Invalid(String),

    #[error("a file already exists at {0}")]
    AlreadyExists(PathBuf),
}

impl AppError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }
}

pub type Result<T> = std::result::Result<T, AppError>;

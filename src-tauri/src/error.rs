//! Application error type. Serialized to the frontend as `{ kind, message, providerKind?, retryable? }`.
//! Messages must never contain API keys, Authorization headers, transcript text or audio.

use serde::Serialize;

use crate::transcription::types::ProviderError;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    NotFound(String),
    #[error("Database error: {0}")]
    Database(String),
    #[error("Audio error: {0}")]
    Audio(String),
    #[error("{0}")]
    Provider(ProviderError),
    #[error("Credential store error: {0}")]
    Credential(String),
    #[error("{0}")]
    Media(String),
    #[error("File error: {0}")]
    Io(String),
    #[error("{0}")]
    Insertion(String),
    #[error("{0}")]
    Busy(String),
    /// The account or the cloud storage.
    #[error("{0}")]
    Cloud(String),
    #[error("Operation cancelled")]
    Cancelled,
    #[error("{0}")]
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn kind(&self) -> &'static str {
        match self {
            AppError::Validation(_) => "validation",
            AppError::NotFound(_) => "not_found",
            AppError::Database(_) => "database",
            AppError::Audio(_) => "audio",
            AppError::Provider(_) => "provider",
            AppError::Credential(_) => "credential",
            AppError::Media(_) => "media",
            AppError::Io(_) => "io",
            AppError::Insertion(_) => "insertion",
            AppError::Busy(_) => "busy",
            AppError::Cloud(_) => "cloud",
            AppError::Cancelled => "cancelled",
            AppError::Internal(_) => "internal",
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SerializedError<'a> {
    kind: &'a str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider_kind: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retryable: Option<bool>,
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let (provider_kind, provider, retryable) = match self {
            AppError::Provider(p) => (Some(p.kind.as_str()), Some(p.provider.as_str()), Some(p.retryable())),
            _ => (None, None, None),
        };
        SerializedError { kind: self.kind(), message: self.to_string(), provider_kind, provider, retryable }
            .serialize(serializer)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Database(e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e.to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::Internal(format!("JSON error: {e}"))
    }
}

impl From<hound::Error> for AppError {
    fn from(e: hound::Error) -> Self {
        AppError::Audio(format!("WAV error: {e}"))
    }
}

impl From<ProviderError> for AppError {
    fn from(e: ProviderError) -> Self {
        AppError::Provider(e)
    }
}

impl From<tauri::Error> for AppError {
    fn from(e: tauri::Error) -> Self {
        AppError::Internal(e.to_string())
    }
}

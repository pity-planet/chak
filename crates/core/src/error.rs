use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    PermissionDenied,
    Unsupported,
    InvalidInput,
    Conflict,
    NotFound,
    Timeout,
    Cancelled,
    PartialFailure,
    SecurityDenied,
    Internal,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PermissionDenied => "PermissionDenied",
            Self::Unsupported => "Unsupported",
            Self::InvalidInput => "InvalidInput",
            Self::Conflict => "Conflict",
            Self::NotFound => "NotFound",
            Self::Timeout => "Timeout",
            Self::Cancelled => "Cancelled",
            Self::PartialFailure => "PartialFailure",
            Self::SecurityDenied => "SecurityDenied",
            Self::Internal => "Internal",
        }
    }
}

/// `message` is shown to the user, so it must never contain file names, paths, keys or document text.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{}: {message}", code.as_str())]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub partial: Option<Value>,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), partial: None }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }
    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unsupported, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
}

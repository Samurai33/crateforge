//! The error contract shared by every IPC command (ARCHITECTURE.md §3).
//!
//! Messages are safe to show to users: never put raw OS errors or full paths in `message`
//! (SECURITY.md §4). Put diagnostic detail in `detail`, which the UI only shows on demand.

use serde::Serialize;
use specta::Type;

/// Stable, machine-readable error categories. The UI maps each code to an i18n message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Input failed validation (bad argument from the UI).
    InvalidInput,
    /// The requested entity does not exist.
    NotFound,
    /// A path is outside the user-approved roots or otherwise refused by policy.
    PathNotAllowed,
    /// The operation was cancelled by the user.
    Cancelled,
    /// A DJ application holds its database open; it must be closed first.
    TargetAppRunning,
    /// Post-write verification failed and the change was rolled back.
    VerificationFailed,
    /// A write job is running; try again when it finishes.
    Busy,
    /// The action conflicts with a newer change (e.g. undo of a value edited since).
    Conflict,
    /// A backup file is damaged or is not a CrateForge library (SYS-01 restore).
    BackupInvalid,
    /// A backup was made by a newer version of the app than this one.
    BackupTooNew,
    /// Unexpected failure; see `detail`.
    Internal,
}

/// Error returned by every command: `{ code, message, detail? }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct ApiError {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn internal(detail: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, "Something went wrong.").with_detail(detail)
    }
}

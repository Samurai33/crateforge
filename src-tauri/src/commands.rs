//! IPC commands. Keep them thin: validate → call a crate → map the error to `cf_core::ApiError`
//! (CLAUDE.md). Infallible commands return their value directly. Every command must be listed in
//! `build.rs` `COMMANDS` and granted in `capabilities/main.json`.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::{
    history::BatchSummary,
    library::{TrackPage, TrackQuery},
};
use cf_jobs::JobInfo;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::state::AppState;

/// Basic facts about the running app, used by the About dialog and diagnostics.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppInfo {
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) os: String,
    pub(crate) arch: String,
}

/// Returns the app name, version and platform.
#[tauri::command]
#[specta::specta]
pub(crate) fn app_info() -> AppInfo {
    AppInfo {
        name: "CrateForge".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
    }
}

/// One window of the track grid (never the whole library; ARCHITECTURE.md §3).
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_page(
    state: State<'_, AppState>,
    query: TrackQuery,
) -> Result<TrackPage, ApiError> {
    if query.limit == 0 || query.limit > cf_db::library::MAX_PAGE {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "page size out of range",
        ));
    }
    if query.search.as_ref().is_some_and(|s| s.len() > 500) {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "search text too long",
        ));
    }
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.track_page(&query)).await
}

/// Current and recently finished background jobs, newest first.
#[tauri::command]
#[specta::specta]
pub(crate) fn jobs_list(state: State<'_, AppState>) -> Vec<JobInfo> {
    state.jobs.list()
}

/// Asks a job to stop at its next checkpoint. Returns `false` if the job is unknown.
#[tauri::command]
#[specta::specta]
pub(crate) fn job_cancel(state: State<'_, AppState>, id: u32) -> bool {
    state.jobs.cancel(id)
}

/// Undo history, newest first (at most 200 entries).
#[tauri::command]
#[specta::specta]
pub(crate) async fn history_list(
    state: State<'_, AppState>,
    limit: u32,
) -> Result<Vec<BatchSummary>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.history(limit.min(200))).await
}

/// Reverts the latest action. `None` when there is nothing to undo.
#[tauri::command]
#[specta::specta]
pub(crate) async fn history_undo(
    state: State<'_, AppState>,
) -> Result<Option<BatchSummary>, ApiError> {
    exclusive(&state, |db| db.undo(now_ms())).await
}

/// Re-applies the most recently undone action. `None` when there is nothing to redo.
#[tauri::command]
#[specta::specta]
pub(crate) async fn history_redo(
    state: State<'_, AppState>,
) -> Result<Option<BatchSummary>, ApiError> {
    exclusive(&state, |db| db.redo(now_ms())).await
}

/// Runs database work off the IPC thread and maps errors to the public contract.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cf_db::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(join_error)?
        .map_err(db_error)
}

/// A short synchronous write that must not interleave with a running write job (undo/redo):
/// takes the global write lock without waiting, or answers `busy`.
async fn exclusive<T: Send + 'static>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&cf_db::Db) -> cf_db::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    let jobs = state.jobs.clone();
    tauri::async_runtime::spawn_blocking(move || jobs.try_exclusive(|| f(&db)))
        .await
        .map_err(join_error)?
        .ok_or_else(|| {
            ApiError::new(
                ErrorCode::Busy,
                "A background task is changing the library.",
            )
        })?
        .map_err(db_error)
}

fn join_error(e: tauri::Error) -> ApiError {
    // Panic payloads can contain paths or user data: log them, don't send them.
    tracing::error!(error = %e, "background task failed");
    ApiError::internal("background task failed")
}

fn db_error(e: cf_db::DbError) -> ApiError {
    match e {
        cf_db::DbError::Invalid(what) => ApiError::new(ErrorCode::InvalidInput, what),
        cf_db::DbError::Conflict(what) => ApiError::new(ErrorCode::Conflict, what),
        cf_db::DbError::NotUndoable => {
            ApiError::new(ErrorCode::Conflict, "This action can't be undone.")
        }
        other => ApiError::internal(other.to_string()),
    }
}

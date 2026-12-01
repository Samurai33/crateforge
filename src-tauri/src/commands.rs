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

/// Asks the user for a music folder (native dialog, opened from Rust — the webview has no dialog
/// permission), approves it as a library root and starts the import job. `None` = dialog cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_import_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<u32>, ApiError> {
    use tauri_plugin_dialog::DialogExt as _;
    // Dev-only automation hook (never compiled into releases): answers the dialog in UI tests.
    #[cfg(feature = "dev-tools")]
    if let Some(folder) = std::env::var_os("CF_DEV_PICK_FOLDER") {
        return start_import(&state, std::path::PathBuf::from(folder)).map(Some);
    }
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .map_err(join_error)?;
    let Some(folder) = picked.and_then(|f| f.into_path().ok()) else {
        return Ok(None);
    };
    start_import(&state, folder).map(Some)
}

/// Approves `folder` as a library root and starts the import job.
fn start_import(state: &AppState, folder: std::path::PathBuf) -> Result<u32, ApiError> {
    state.approve_root(&folder).map_err(|e| {
        tracing::warn!(error = %e, "folder not approved");
        ApiError::new(
            ErrorCode::PathNotAllowed,
            "This folder can't be used as a library folder.",
        )
    })?;
    let root = state
        .roots
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .check(&folder)
        .map_err(|_| ApiError::new(ErrorCode::PathNotAllowed, "Folder not allowed."))?;
    let db = std::sync::Arc::clone(&state.db);
    let id = state
        .jobs
        .spawn(
            cf_jobs::JobKind::Import,
            cf_jobs::JobMode::Write,
            "jobs.import",
            move |ctx| {
                let progress = |phase: cf_scan::import::Phase, done: usize, total: usize| {
                    let key = match phase {
                        cf_scan::import::Phase::Scanning => "jobs.phase.scanning",
                        cf_scan::import::Phase::Reading => "jobs.phase.reading",
                    };
                    let clamp = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
                    ctx.progress(clamp(done), clamp(total), Some(key));
                };
                let cancelled = || ctx.checkpoint().is_err();
                let report =
                    cf_scan::import::import_folder(&db, &root, now_ms(), &progress, &cancelled)
                        .map_err(|e| cf_jobs::JobError::failed("errors.import_failed", e))?;
                tracing::info!(?report, "import finished");
                if report.cancelled {
                    return Err(cf_jobs::JobError::Cancelled);
                }
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(id)
}

/// Track ids cross IPC as JS numbers; only positive integers are valid.
fn track_id(id: f64) -> Result<i64, ApiError> {
    #[allow(clippy::cast_possible_truncation)] // checked: integral and within i64 below 2^53
    let as_int = id as i64;
    if (1.0..=9_007_199_254_740_991.0).contains(&id) && id.fract() == 0.0 {
        Ok(as_int)
    } else {
        Err(ApiError::new(ErrorCode::InvalidInput, "invalid track id"))
    }
}

/// Loads a track into the preview player (LIB-05) and optionally starts it. State changes arrive
/// as `playerChanged` events.
#[tauri::command]
#[specta::specta]
pub(crate) async fn player_load(
    state: State<'_, AppState>,
    track: f64,
    autoplay: bool,
) -> Result<(), ApiError> {
    let id = track_id(track)?;
    let files = state.files();
    // Opening may wake a sleeping drive: keep it off the IPC thread.
    let (file, info) = tauri::async_runtime::spawn_blocking(move || files.open(id))
        .await
        .map_err(join_error)??;
    let extension = std::path::Path::new(&info.path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    #[allow(clippy::cast_precision_loss)] // ms stay far below 2^53
    let hint = info.duration_ms.map(|ms| ms as f64);
    state.player.load(track, file, extension, hint, autoplay);
    Ok(())
}

/// Play ↔ pause (restarts a track that ended).
#[tauri::command]
#[specta::specta]
pub(crate) fn player_toggle(state: State<'_, AppState>) {
    state.player.toggle();
}

/// Jumps to `position_ms` (clamped to the track).
#[tauri::command]
#[specta::specta]
pub(crate) fn player_seek(state: State<'_, AppState>, position_ms: f64) -> Result<(), ApiError> {
    if !position_ms.is_finite() {
        return Err(ApiError::new(ErrorCode::InvalidInput, "invalid position"));
    }
    state.player.seek(position_ms);
    Ok(())
}

/// Unloads the current track.
#[tauri::command]
#[specta::specta]
pub(crate) fn player_stop(state: State<'_, AppState>) {
    state.player.stop();
}

/// Output volume, 0.0 ..= 1.0.
#[tauri::command]
#[specta::specta]
pub(crate) fn player_set_volume(state: State<'_, AppState>, volume: f64) -> Result<(), ApiError> {
    if !(0.0..=1.0).contains(&volume) {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "volume out of range",
        ));
    }
    state.player.set_volume(volume);
    Ok(())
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

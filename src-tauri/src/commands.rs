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

/// Autocomplete for the search box (LIB-13): completions for the last word of `input`.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_suggest(
    state: State<'_, AppState>,
    input: String,
) -> Result<Vec<cf_db::query::Suggestion>, ApiError> {
    if input.len() > 500 {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "search text too long",
        ));
    }
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.suggest(&input)).await
}

/// Asks the user for a music folder (native dialog, opened from Rust — the webview has no dialog
/// permission), approves it as a library root and starts the import job. `None` = dialog cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_import_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<u32>, ApiError> {
    let Some(folder) = pick_folder(app).await? else {
        return Ok(None);
    };
    start_import(&state, folder, false).map(Some)
}

/// Like [`library_import_folder`], then mirrors the folder tree as playlists under a top folder
/// named after it (SYNC-21): one playlist per folder holding audio files.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_import_folder_as_playlists(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<u32>, ApiError> {
    let Some(folder) = pick_folder(app).await? else {
        return Ok(None);
    };
    start_import(&state, folder, true).map(Some)
}

/// SYNC-21: the playlists for an imported folder, matched to the tracks just imported by path.
fn folder_playlists(
    db: &cf_db::Db,
    root: &cf_scan::GuardedPath,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), cf_jobs::JobError> {
    let fail = |e: &dyn std::fmt::Display| cf_jobs::JobError::failed("errors.import_failed", e);
    let found = cf_scan::walk::find_audio(root, |_| {}, || !cancelled());
    if cancelled() {
        return Err(cf_jobs::JobError::Cancelled);
    }
    let Some(root_key) = cf_scan::walk::path_key(root.as_path()) else {
        return Err(fail(&"folder path is not UTF-8"));
    };
    let root_name = root_key
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("Music")
        .to_owned();
    let files: Vec<String> = found.into_iter().map(|f| f.key).collect();
    let snap = cf_formats::folders::tree(&root_key, &root_name, &files).map_err(|e| fail(&e))?;
    let opts = cf_db::snapshot::ImportOptions {
        playlists_only: true,
        import_cues: false,
        keep_existing_grids: true,
        fill_empty_only: true,
        folder_name: root_name,
    };
    let report = db
        .import_snapshot(&snap, &opts, now_ms(), cancelled)
        .map_err(|e| match e {
            cf_db::DbError::Cancelled => cf_jobs::JobError::Cancelled,
            other => fail(&other),
        })?;
    tracing::info!(?report, "folder playlists imported");
    Ok(())
}

/// Native folder picker, opened from Rust (the webview has no dialog permission). `None` =
/// cancelled.
pub(crate) async fn pick_folder(
    app: tauri::AppHandle,
) -> Result<Option<std::path::PathBuf>, ApiError> {
    use tauri_plugin_dialog::DialogExt as _;
    // Dev-only automation hook (never compiled into releases): answers the dialog in UI tests.
    #[cfg(feature = "dev-tools")]
    if let Some(folder) = std::env::var_os("CF_DEV_PICK_FOLDER") {
        drop(app);
        return Ok(Some(std::path::PathBuf::from(folder)));
    }
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .map_err(join_error)?;
    Ok(picked.and_then(|f| f.into_path().ok()))
}

/// Approves `folder` as a library root and starts the import job (`as_playlists`: then mirror
/// its folder tree as playlists, SYNC-21).
fn start_import(
    state: &AppState,
    folder: std::path::PathBuf,
    as_playlists: bool,
) -> Result<u32, ApiError> {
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
    let cache = std::sync::Arc::clone(&state.cache);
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
                let report = cf_scan::import::import_folder(
                    &db,
                    &root,
                    now_ms(),
                    &*cache,
                    &progress,
                    &cancelled,
                )
                .map_err(|e| cf_jobs::JobError::failed("errors.import_failed", e))?;
                tracing::info!(?report, "import finished");
                if report.cancelled {
                    return Err(cf_jobs::JobError::Cancelled);
                }
                if as_playlists {
                    folder_playlists(&db, &root, &cancelled)?;
                }
                // Fresh statistics after a big import keep the sort indexes in use (E04).
                if let Err(e) = db.optimize() {
                    tracing::warn!(error = %e, "optimize after import failed");
                }
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(id)
}

/// Track ids cross IPC as JS numbers; only positive integers are valid.
pub(crate) fn track_id(id: f64) -> Result<i64, ApiError> {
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

/// The track's overview waveform (ANA-01 overview). Returns the cached one, or `None` while a
/// background job computes it; `waveformReady` fires when it is ready.
#[tauri::command]
#[specta::specta]
pub(crate) async fn waveform_overview(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    track: f64,
) -> Result<Option<cf_audio::waveform::Overview>, ApiError> {
    use cf_audio::waveform::{self, FileStamp};
    let id = track_id(track)?;
    let db = std::sync::Arc::clone(&state.db);
    let cache = std::sync::Arc::clone(&state.cache);
    let cached = tauri::async_runtime::spawn_blocking(move || {
        let info = db
            .track_file(id)
            .map_err(db_error)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "Track not found."))?;
        let stamp = FileStamp {
            size: info.file_size.unwrap_or(-1),
            mtime_ms: info.file_mtime.unwrap_or(-1),
        };
        let path = cache.path("waveforms", &format!("{id}.bin"));
        Ok::<_, ApiError>(
            cache
                .read(&path)
                .and_then(|bytes| waveform::decode(&bytes, stamp)),
        )
    })
    .await
    .map_err(join_error)??;
    if cached.is_some() {
        return Ok(cached);
    }
    start_waveform_job(&app, &state, id, track)?;
    Ok(None)
}

/// One job per track at a time; the job removes itself from `waveforms_running` when it ends.
fn start_waveform_job(
    app: &tauri::AppHandle,
    state: &AppState,
    id: i64,
    track: f64,
) -> Result<(), ApiError> {
    use cf_audio::waveform::{self, FileStamp};
    use tauri_specta::Event as _;

    struct Running(
        std::sync::Arc<std::sync::Mutex<std::collections::HashSet<i64>>>,
        i64,
    );
    impl Drop for Running {
        fn drop(&mut self) {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&self.1);
        }
    }

    let running = std::sync::Arc::clone(&state.waveforms_running);
    if !running
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(id)
    {
        return Ok(());
    }
    let guard = Running(running, id);
    // Bounded: only the latest track's waveform matters; the previous job stops at its next
    // packet, so skimming through tracks never piles up full-file decodes.
    let mut current = state
        .waveform_job
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(previous) = current.take() {
        state.jobs.cancel(previous);
    }
    let files = state.files();
    let cache = std::sync::Arc::clone(&state.cache);
    let app = app.clone();
    let job = state
        .jobs
        .spawn(
            cf_jobs::JobKind::Analyze,
            cf_jobs::JobMode::Read,
            "jobs.waveform",
            move |ctx| {
                let _running = guard;
                let (file, info) = files
                    .open(id)
                    .map_err(|e| cf_jobs::JobError::failed("errors.not_found", e.message))?;
                let extension = std::path::Path::new(&info.path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                let cancelled = || ctx.checkpoint().is_err();
                let overview =
                    waveform::compute(file, extension.as_deref(), &cancelled).map_err(|e| {
                        if cancelled() {
                            cf_jobs::JobError::Cancelled
                        } else {
                            cf_jobs::JobError::failed("errors.waveform_failed", e)
                        }
                    })?;
                let stamp = FileStamp {
                    size: info.file_size.unwrap_or(-1),
                    mtime_ms: info.file_mtime.unwrap_or(-1),
                };
                let bytes = waveform::encode(&overview, stamp)
                    .map_err(|e| cf_jobs::JobError::failed("errors.waveform_failed", e))?;
                cache
                    .write(&cache.path("waveforms", &format!("{id}.bin")), &bytes)
                    .map_err(|e| cf_jobs::JobError::failed("errors.waveform_failed", e))?;
                if let Err(e) = (crate::events::WaveformReady { track_id: track }).emit(&app) {
                    tracing::warn!(error = %e, "failed to emit waveform ready");
                }
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))?;
    *current = Some(job);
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

/// Every field of one track, for the inspector (LIB-06). `None` if it no longer exists.
#[tauri::command]
#[specta::specta]
pub(crate) async fn track_details(
    state: State<'_, AppState>,
    track: f64,
) -> Result<Option<cf_db::library::TrackDetails>, ApiError> {
    let id = track_id(track)?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.track_details(id)).await
}

/// Saved views (LIB-03): named search + sort + columns.
#[tauri::command]
#[specta::specta]
pub(crate) async fn views_list(
    state: State<'_, AppState>,
) -> Result<Vec<cf_db::views::SavedView>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.views()).await
}

/// Saves a view (replacing one with the same name). Returns the updated list.
#[tauri::command]
#[specta::specta]
pub(crate) async fn views_save(
    state: State<'_, AppState>,
    view: cf_db::views::SavedView,
) -> Result<Vec<cf_db::views::SavedView>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.save_view(view)).await
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn views_delete(
    state: State<'_, AppState>,
    name: String,
) -> Result<Vec<cf_db::views::SavedView>, ApiError> {
    if name.len() > 1024 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "name too long"));
    }
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.delete_view(&name)).await
}

/// Cues, playlists, change history and DJ-app links of one track (inspector tabs, LIB-06).
#[tauri::command]
#[specta::specta]
pub(crate) async fn track_activity(
    state: State<'_, AppState>,
    track: f64,
) -> Result<cf_db::activity::TrackActivity, ApiError> {
    let id = track_id(track)?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.track_activity(id)).await
}

/// Sets one field on the given tracks as a single undoable action (TAG-01). `value` is the text
/// the user typed (blank clears); it's parsed and validated in Rust. Returns how many values
/// changed.
#[tauri::command]
#[specta::specta]
pub(crate) async fn track_edit(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    field: cf_db::edit::EditField,
    value: Option<String>,
) -> Result<u32, ApiError> {
    if track_ids.is_empty() || track_ids.len() > cf_db::edit::MAX_EDIT_TRACKS {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "track count out of range",
        ));
    }
    if value.as_ref().is_some_and(|v| v.len() > 8192) {
        return Err(ApiError::new(ErrorCode::InvalidInput, "value too long"));
    }
    let ids = track_ids
        .into_iter()
        .map(track_id)
        .collect::<Result<Vec<_>, _>>()?;
    exclusive_tracks(&state, ids.len(), move |db| {
        db.edit_tracks(&ids, field, value.as_deref(), now_ms())
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Track ids at grid positions `[start, end)` of a query (the grid selects by position).
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_track_ids(
    state: State<'_, AppState>,
    query: TrackQuery,
    ranges: Vec<(u32, u32)>,
) -> Result<Vec<f64>, ApiError> {
    if ranges.len() > 100_000 || query.search.as_ref().is_some_and(|s| s.len() > 500) {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "selection too large",
        ));
    }
    let db = std::sync::Arc::clone(&state.db);
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    blocking(move || {
        db.track_ids_at(&query, &ranges)
            .map(|ids| ids.into_iter().map(|id| id as f64).collect())
    })
    .await
}

/// Each bulk-editable field's shared value, or "mixed", across the given tracks (TAG-01).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tracks_field_summary(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
) -> Result<Vec<cf_db::bulk::FieldSummary>, ApiError> {
    let ids = ids_from(track_ids)?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.field_summary(&ids)).await
}

/// What a bulk edit / find & replace would change (TAG-01/02), without changing anything.
#[tauri::command]
#[specta::specta]
pub(crate) async fn tracks_bulk_preview(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    edits: Vec<cf_db::bulk::BulkEdit>,
) -> Result<cf_db::bulk::BulkPreview, ApiError> {
    let ids = ids_from(track_ids)?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.bulk_preview(&ids, &edits)).await
}

/// Applies a bulk edit / find & replace as one undoable action, in a write job (backup first).
/// Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn tracks_bulk_apply(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    edits: Vec<cf_db::bulk::BulkEdit>,
) -> Result<u32, ApiError> {
    let ids = ids_from(track_ids)?;
    cf_db::bulk::validate(&edits).map_err(db_error)?;
    let db = std::sync::Arc::clone(&state.db);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::SmartFix,
            cf_jobs::JobMode::Write,
            "jobs.bulkEdit",
            move |ctx| {
                let applied = db
                    .bulk_apply(&ids, &edits, now_ms(), &|| ctx.checkpoint().is_err())
                    .map_err(|e| match e {
                        cf_db::DbError::Cancelled => cf_jobs::JobError::Cancelled,
                        other => cf_jobs::JobError::failed("errors.edit_failed", other),
                    })?;
                tracing::info!(
                    changed = applied.changes,
                    locked_skipped = applied.locked_skipped,
                    "bulk edit applied"
                );
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

pub(crate) fn ids_from(track_ids: Vec<f64>) -> Result<Vec<i64>, ApiError> {
    if track_ids.is_empty() || track_ids.len() > cf_db::edit::MAX_EDIT_TRACKS {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "track count out of range",
        ));
    }
    track_ids.into_iter().map(track_id).collect()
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
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> cf_db::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(join_error)?
        .map_err(db_error)
}

/// A short synchronous write that must not interleave with a running write job (undo/redo):
/// takes the global write lock without waiting, or answers `busy`.
pub(crate) async fn exclusive<T: Send + 'static>(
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

/// Above this many tracks a synchronous edit takes an auto-backup first (SYS-01), like a write job.
pub(crate) const BACKUP_ABOVE: usize = 1_000;

/// [`exclusive`] with an auto-backup first (SYS-01): for writes that are large or can't be undone.
/// A failed backup refuses the write.
pub(crate) async fn exclusive_backed<T: Send + 'static>(
    state: &State<'_, AppState>,
    label: &'static str,
    f: impl FnOnce(&cf_db::Db) -> cf_db::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    let jobs = state.jobs.clone();
    tauri::async_runtime::spawn_blocking(move || {
        jobs.try_exclusive_backed(cf_jobs::JobKind::Backup, label, || f(&db))
    })
    .await
    .map_err(join_error)?
    .ok_or_else(|| {
        ApiError::new(
            ErrorCode::Busy,
            "A background task is changing the library.",
        )
    })?
    .map_err(|e| {
        tracing::error!(error = ?e, "backup before write failed");
        ApiError::internal("backup failed")
    })?
    .map_err(db_error)
}

/// [`exclusive`] for edits of `n` tracks: backed up first above [`BACKUP_ABOVE`].
pub(crate) async fn exclusive_tracks<T: Send + 'static>(
    state: &State<'_, AppState>,
    n: usize,
    f: impl FnOnce(&cf_db::Db) -> cf_db::Result<T> + Send + 'static,
) -> Result<T, ApiError> {
    if n > BACKUP_ABOVE {
        exclusive_backed(state, "jobs.bulkEdit", f).await
    } else {
        exclusive(state, f).await
    }
}

pub(crate) fn join_error(e: tauri::Error) -> ApiError {
    // Panic payloads can contain paths or user data: log them, don't send them.
    tracing::error!(error = %e, "background task failed");
    ApiError::internal("background task failed")
}

pub(crate) fn db_error(e: cf_db::DbError) -> ApiError {
    match e {
        cf_db::DbError::Invalid(what) => ApiError::new(ErrorCode::InvalidInput, what),
        cf_db::DbError::Conflict(what) => ApiError::new(ErrorCode::Conflict, what),
        cf_db::DbError::NotUndoable => {
            ApiError::new(ErrorCode::Conflict, "This action can't be undone.")
        }
        cf_db::DbError::Cancelled => ApiError::new(ErrorCode::Cancelled, "cancelled"),
        other => ApiError::internal(other.to_string()),
    }
}

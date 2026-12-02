//! Library depth (E25): field locks (SAFE-08), Reload tags (LIB-19), Find broken tracks (LIB-20),
//! notification details (LIB-25), active-filter terms and durations (LIB-18), tag order (TAG-12).
//! Thin commands: the logic lives in `cf_db::{locks, reload, checks, details, query}`,
//! `cf_tags::read` and `cf_audio::check`. Files are opened only through `TrackFiles`
//! (drive remap + `fs_guard`).

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::{
    checks::{BrokenReport, CheckStatus, TrackCheck},
    details::BatchDetails,
    history::TrackField,
    query::QueryTerm,
    reload::{ReloadItem, ReloadReport},
};
use cf_jobs::{JobError, JobKind, JobMode};
use rayon::prelude::*;
use serde_json::Value as Json;
use tauri::State;

use crate::{
    commands::{blocking, exclusive_tracks, ids_from, track_id},
    state::{AppState, TrackFiles},
};

/// The last Reload tags result; `None` until a reload finished in this session.
pub(crate) type ReloadCell = Arc<Mutex<Option<ReloadReport>>>;

/// Per-file decode budget (SECURITY.md §3).
const CHECK_BUDGET: Duration = Duration::from_secs(30);
/// Checks are stored in chunks so a cancelled scan keeps what it already found.
const CHECK_CHUNK: usize = 256;

/// Fields a file can give back (LIB-19). Key = the three notations together.
const RELOADABLE: &[TrackField] = &[
    TrackField::Title,
    TrackField::Artist,
    TrackField::Remixer,
    TrackField::Album,
    TrackField::AlbumArtist,
    TrackField::Label,
    TrackField::Genre,
    TrackField::Composer,
    TrackField::Grouping,
    TrackField::Comment,
    TrackField::Mix,
    TrackField::Producer,
    TrackField::Lyricist,
    TrackField::Publisher,
    TrackField::Year,
    TrackField::TrackNo,
    TrackField::DiscNo,
    TrackField::Bpm,
    TrackField::KeyCamelot,
    TrackField::Rating,
];

/// The fields Reload tags can re-read, for the dialog.
#[tauri::command]
#[specta::specta]
pub(crate) fn tracks_reloadable_fields() -> Vec<TrackField> {
    RELOADABLE.to_vec()
}

/// Locks or unlocks fields of tracks (SAFE-08) as one undo step. Returns how many (track, field)
/// pairs changed.
#[tauri::command]
#[specta::specta]
pub(crate) async fn fields_set_locked(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    fields: Vec<TrackField>,
    locked: bool,
) -> Result<u32, ApiError> {
    let ids = ids_from(track_ids)?;
    if fields.is_empty() || fields.len() > 32 {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "field count out of range",
        ));
    }
    // Big selections are backed up first, like a bulk edit.
    exclusive_tracks(&state, ids.len(), move |db| {
        db.set_fields_locked(&ids, &fields, locked, now_ms())
    })
    .await
}

/// The parsed terms of a search, for the active-filters bar (LIB-18).
#[tauri::command]
#[specta::specta]
pub(crate) fn library_query_explain(query: String) -> Result<Vec<QueryTerm>, ApiError> {
    if query.len() > 4096 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "query too long"));
    }
    Ok(cf_db::query::query_explain(&query))
}

/// Grid type-ahead: row position of the first track in this list whose `column` starts with
/// `prefix` (UX.md §2), or `None`.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_type_ahead(
    state: State<'_, AppState>,
    query: cf_db::library::TrackQuery,
    column: cf_db::library::TrackColumn,
    prefix: String,
) -> Result<Option<u32>, ApiError> {
    if query.search.as_ref().is_some_and(|s| s.len() > 500) || prefix.len() > 256 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "input too long"));
    }
    let db = Arc::clone(&state.db);
    blocking(move || db.type_ahead(&query, column, &prefix)).await
}

/// Total duration (ms) of the given tracks (status bar, LIB-18).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tracks_duration(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
) -> Result<f64, ApiError> {
    let ids = ids_from(track_ids)?;
    let db = Arc::clone(&state.db);
    blocking(move || db.tracks_duration(&ids)).await
}

/// What changed in one undo step (LIB-25), paged.
#[tauri::command]
#[specta::specta]
pub(crate) async fn history_details(
    state: State<'_, AppState>,
    batch_id: f64,
    offset: u32,
    limit: u32,
) -> Result<BatchDetails, ApiError> {
    let id = track_id(batch_id)?;
    let db = Arc::clone(&state.db);
    blocking(move || db.history_details(id, offset, limit)).await
}

/// Sets the order of the tag categories (TAG-12).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_categories_reorder(
    state: State<'_, AppState>,
    ids: Vec<f64>,
) -> Result<(), ApiError> {
    let ids = reorder_ids(ids)?;
    let db = Arc::clone(&state.db);
    blocking(move || db.reorder_categories(&ids)).await
}

/// Sets the order of the tags inside one category (TAG-12).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tags_reorder(
    state: State<'_, AppState>,
    category: f64,
    ids: Vec<f64>,
) -> Result<(), ApiError> {
    let category = track_id(category)?;
    let ids = reorder_ids(ids)?;
    let db = Arc::clone(&state.db);
    blocking(move || db.reorder_tags(category, &ids)).await
}

fn reorder_ids(ids: Vec<f64>) -> Result<Vec<i64>, ApiError> {
    if ids.len() > 10_000 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "too many items"));
    }
    ids.into_iter().map(track_id).collect()
}

/// Re-reads the chosen fields from the files of the given tracks (LIB-19) as a write job (backup
/// first). One undo step per field, plus one for existence and duration. The result is read with
/// `tracksReloadResult` when the job is done.
#[tauri::command]
#[specta::specta]
pub(crate) fn tracks_reload_tags(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    fields: Vec<TrackField>,
) -> Result<u32, ApiError> {
    let ids = ids_from(track_ids)?;
    if fields.is_empty() || fields.iter().any(|f| !RELOADABLE.contains(f)) {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "field not reloadable",
        ));
    }
    let mut fields = fields;
    if fields.contains(&TrackField::KeyCamelot) {
        fields.extend([TrackField::KeyOpen, TrackField::KeyMusical]);
    }
    let db = Arc::clone(&state.db);
    let files = state.files();
    let cell = Arc::clone(&state.reload_report);
    state
        .jobs
        .spawn(
            JobKind::ScanFolder,
            JobMode::Write,
            "jobs.reloadTags",
            move |ctx| {
                let total = u32::try_from(ids.len()).unwrap_or(u32::MAX);
                let done = AtomicU32::new(0);
                ctx.progress(0, total, Some("jobs.phase.reading"));
                let items: Vec<Option<ReloadItem>> = ids
                    .par_iter()
                    .map(|&id| {
                        if ctx.checkpoint().is_err() {
                            return None;
                        }
                        let item = reload_item(&files, id);
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        ctx.progress(n, total, Some("jobs.phase.reading"));
                        Some(item)
                    })
                    .collect();
                ctx.checkpoint()?;
                let items: Vec<ReloadItem> = items.into_iter().flatten().collect();
                let report = db
                    .apply_reload(&items, &fields, now_ms())
                    .map_err(|e| JobError::failed("errors.edit_failed", e))?;
                tracing::info!(
                    changed = report.changed_fields,
                    locked_skipped = report.locked_skipped,
                    missing = report.missing,
                    "reload tags finished"
                );
                *cell.lock().unwrap_or_else(PoisonError::into_inner) = Some(report);
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// The result of the last Reload tags job of this session.
#[tauri::command]
#[specta::specta]
pub(crate) fn tracks_reload_result(state: State<'_, AppState>) -> Option<ReloadReport> {
    *state
        .reload_report
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Reads one track's file. A file that is gone or unreadable gives `exists: false` and no values,
/// so nothing is cleared.
fn reload_item(files: &TrackFiles, id: i64) -> ReloadItem {
    let gone = ReloadItem {
        track_id: id,
        values: Vec::new(),
        exists: false,
        duration_ms: None,
    };
    let Ok((path, _)) = files.path(id) else {
        return gone;
    };
    let Ok(tags) = cf_tags::read_tags(&path) else {
        // The file is there but its tags can't be read: keep the stored values.
        return ReloadItem {
            exists: true,
            ..gone
        };
    };
    let text = |v: Option<String>| v.map_or(Json::Null, Json::from);
    let title = tags
        .title
        .or_else(|| path.file_stem().and_then(|s| s.to_str()).map(str::to_owned));
    // Text follows the file (an empty tag clears the field). Numbers are written only when the
    // file has one, so a BPM or key from a DJ app or analysis is not wiped by a bare file.
    let mut values = vec![
        (TrackField::Title, text(title)),
        (TrackField::Artist, text(tags.artist)),
        (TrackField::Remixer, text(tags.remixer)),
        (TrackField::Album, text(tags.album)),
        (TrackField::AlbumArtist, text(tags.album_artist)),
        (TrackField::Label, text(tags.label)),
        (TrackField::Genre, text(tags.genre)),
        (TrackField::Composer, text(tags.composer)),
        (TrackField::Grouping, text(tags.grouping)),
        (TrackField::Comment, text(tags.comment)),
        (TrackField::Mix, text(tags.mix)),
        (TrackField::Producer, text(tags.producer)),
        (TrackField::Lyricist, text(tags.lyricist)),
        (TrackField::Publisher, text(tags.publisher)),
    ];
    let numbers = [
        (TrackField::Year, tags.year.map(Json::from)),
        (TrackField::TrackNo, tags.track_no.map(Json::from)),
        (TrackField::DiscNo, tags.disc_no.map(Json::from)),
        (TrackField::Bpm, tags.bpm.map(Json::from)),
        (TrackField::Rating, tags.rating.map(Json::from)),
        (TrackField::KeyCamelot, tags.key_camelot.map(Json::from)),
        (TrackField::KeyOpen, tags.key_open.map(Json::from)),
        (TrackField::KeyMusical, tags.key_musical.map(Json::from)),
    ];
    values.extend(numbers.into_iter().filter_map(|(f, v)| v.map(|v| (f, v))));
    ReloadItem {
        track_id: id,
        values,
        exists: true,
        duration_ms: tags.duration_ms,
    }
}

/// Decodes the files of the given tracks (none = the whole library) to find corrupt or truncated
/// ones (LIB-20). A read job: it writes only its own results (`track_check`). Files unchanged
/// since an `ok` check are skipped unless `recheck`. Fetch the result with `brokenReport`.
#[tauri::command]
#[specta::specta]
pub(crate) fn broken_scan(
    state: State<'_, AppState>,
    track_ids: Option<Vec<f64>>,
    recheck: bool,
) -> Result<u32, ApiError> {
    let chosen = track_ids.map(ids_from).transpose()?;
    let db = Arc::clone(&state.db);
    let files = state.files();
    state
        .jobs
        .spawn(
            JobKind::ScanFolder,
            JobMode::Read,
            "jobs.brokenScan",
            move |ctx| {
                let failed = |e: cf_db::DbError| JobError::failed("errors.internal", e);
                let ids = match chosen {
                    Some(ids) => ids,
                    None => db
                        .track_paths(false)
                        .map_err(failed)?
                        .into_iter()
                        .map(|t| t.id)
                        .collect(),
                };
                let skip = if recheck {
                    std::collections::HashMap::new()
                } else {
                    db.checks_to_skip(&ids).map_err(failed)?
                };
                let total = u32::try_from(ids.len()).unwrap_or(u32::MAX);
                let done = AtomicU32::new(0);
                ctx.progress(0, total, Some("jobs.phase.checking"));
                for chunk in ids.chunks(CHECK_CHUNK) {
                    ctx.checkpoint()?;
                    let checks: Vec<TrackCheck> = chunk
                        .par_iter()
                        .filter_map(|&id| {
                            if ctx.checkpoint().is_err() {
                                return None;
                            }
                            let check = check_track(&files, id, skip.get(&id).copied());
                            let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                            ctx.progress(n, total, Some("jobs.phase.checking"));
                            check
                        })
                        .collect();
                    db.upsert_checks(&checks).map_err(failed)?;
                }
                tracing::info!(checked = total, "broken-file scan finished");
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// One track's check. `None` = skipped (file unchanged since an `ok` check, or missing: missing
/// files are the missing-file check's job, LIB-08).
fn check_track(files: &TrackFiles, id: i64, ok_at: Option<(i64, i64)>) -> Option<TrackCheck> {
    let (path, _) = files.path(id).ok()?;
    let meta = std::fs::metadata(&path).ok()?;
    let size = i64::try_from(meta.len()).ok();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok());
    if let (Some((s, m)), Some(size), Some(mtime)) = (ok_at, size, mtime)
        && s == size
        && m == mtime
    {
        return None;
    }
    let outcome = cf_audio::check_file(&path, CHECK_BUDGET);
    let status = match outcome.status {
        cf_audio::CheckStatus::Ok => CheckStatus::Ok,
        cf_audio::CheckStatus::Corrupt => CheckStatus::Corrupt,
        cf_audio::CheckStatus::Truncated => CheckStatus::Truncated,
        cf_audio::CheckStatus::Unreadable => CheckStatus::Unreadable,
        cf_audio::CheckStatus::Timeout => CheckStatus::Timeout,
    };
    Some(TrackCheck {
        track_id: id,
        status,
        detail: outcome.detail.map(str::to_owned),
        decoded_ms: outcome.decoded_ms,
        checked_size: size,
        checked_mtime: mtime,
        at: now_ms(),
    })
}

/// The "Find broken tracks" report: counts per status and the worst tracks.
#[tauri::command]
#[specta::specta]
pub(crate) async fn broken_report(
    state: State<'_, AppState>,
    limit: u32,
) -> Result<BrokenReport, ApiError> {
    let db = Arc::clone(&state.db);
    blocking(move || db.broken_report(limit)).await
}

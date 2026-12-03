//! Smart Fixes (FIX-01/02/07): scan the library for each fix, preview a fix's changes, apply the
//! chosen ones as one undoable write job, and ignore a fix for some tracks.
//!
//! The scan and the apply run as jobs (they touch every track); preview runs off the IPC thread.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::{
    edit::{EditField, MAX_EDIT_TRACKS},
    fixes::{FixSource, FixValue},
};
use cf_tags::fixes::{ALL_FIXES, FieldChange, FixField, FixId, FixInput, count_all, suggest};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::{
    commands::{blocking, exclusive, track_id},
    state::AppState,
};

/// Most rows a preview returns (the total is always exact).
const PREVIEW_ROWS: usize = 2_000;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FixCount {
    pub fix: FixId,
    pub count: u32,
}

/// The last scan: counts per fix, and when it ran (`None` = never scanned this session).
#[derive(Debug, Clone, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FixScan {
    pub scanned_at: Option<f64>,
    pub counts: Vec<FixCount>,
}

pub(crate) type FixScanCell = Arc<Mutex<FixScan>>;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FixPreviewRow {
    pub track_id: f64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub changes: Vec<FieldChange>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FixPreview {
    /// Tracks the fix would change (ignored ones left out).
    pub total: u32,
    /// The first [`PREVIEW_ROWS`] of them.
    pub rows: Vec<FixPreviewRow>,
    /// Field changes the apply will skip because the field is locked (SAFE-08).
    pub locked_skipped: u32,
}

fn input(s: &FixSource) -> FixInput {
    FixInput {
        title: s.title.clone(),
        artist: s.artist.clone(),
        remixer: s.remixer.clone(),
        album: s.album.clone(),
        album_artist: s.album_artist.clone(),
        label: s.label.clone(),
        genre: s.genre.clone(),
        composer: s.composer.clone(),
        grouping: s.grouping.clone(),
        comment: s.comment.clone(),
        year: s.year,
        bpm: s.bpm,
        mix: s.mix.clone(),
        release_date: s.release_date.clone(),
        file_stem: std::path::Path::new(&s.path)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_owned),
    }
}

fn edit_field(field: FixField) -> EditField {
    match field {
        FixField::Title => EditField::Title,
        FixField::Artist => EditField::Artist,
        FixField::Remixer => EditField::Remixer,
        FixField::Album => EditField::Album,
        FixField::AlbumArtist => EditField::AlbumArtist,
        FixField::Label => EditField::Label,
        FixField::Genre => EditField::Genre,
        FixField::Composer => EditField::Composer,
        FixField::Grouping => EditField::Grouping,
        FixField::Comment => EditField::Comment,
        FixField::Year => EditField::Year,
        FixField::Bpm => EditField::Bpm,
        FixField::Mix => EditField::Mix,
    }
}

/// Stable text id of a fix (its serde name), for the ignore list.
fn fix_key(fix: FixId) -> String {
    serde_json::to_value(fix)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// `fix id → ignored track ids`.
fn ignores(db: &cf_db::Db) -> cf_db::Result<HashMap<String, HashSet<i64>>> {
    let mut map: HashMap<String, HashSet<i64>> = HashMap::new();
    for (track, fix) in db.fix_ignores()? {
        map.entry(fix).or_default().insert(track);
    }
    Ok(map)
}

/// Starts a scan of the whole library; the counts land in [`fixes_counts`]. Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn fixes_scan(state: State<'_, AppState>) -> Result<u32, ApiError> {
    let db = Arc::clone(&state.db);
    let cell = Arc::clone(&state.fix_scan);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::SmartFix,
            cf_jobs::JobMode::Read,
            "jobs.fixScan",
            move |ctx| {
                let failed = |e: cf_db::DbError| cf_jobs::JobError::failed("errors.internal", e);
                let sources = db.fix_sources(None).map_err(failed)?;
                ctx.checkpoint()?;
                let ignored = ignores(&db).map_err(failed)?;
                let inputs: Vec<FixInput> = sources.iter().map(input).collect();
                let keys: Vec<String> = ALL_FIXES.iter().map(|f| fix_key(*f)).collect();
                let counts = count_all(&inputs, |i, fix| {
                    let key = ALL_FIXES
                        .iter()
                        .position(|f| *f == fix)
                        .and_then(|p| keys.get(p));
                    match (key.and_then(|k| ignored.get(k)), sources.get(i)) {
                        (Some(set), Some(s)) => set.contains(&s.id),
                        _ => false,
                    }
                });
                ctx.checkpoint()?;
                #[allow(clippy::cast_precision_loss)] // ms timestamps stay far below 2^53
                let scan = FixScan {
                    scanned_at: Some(now_ms() as f64),
                    counts: counts
                        .into_iter()
                        .map(|(fix, count)| FixCount { fix, count })
                        .collect(),
                };
                *cell.lock().unwrap_or_else(PoisonError::into_inner) = scan;
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// The last scan's counts (empty until a scan ran).
#[tauri::command]
#[specta::specta]
pub(crate) fn fixes_counts(state: State<'_, AppState>) -> FixScan {
    state
        .fix_scan
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// What one fix would change: the total and the first rows, ignored tracks left out.
#[tauri::command]
#[specta::specta]
pub(crate) async fn fixes_preview(
    state: State<'_, AppState>,
    fix: FixId,
) -> Result<FixPreview, ApiError> {
    let db = Arc::clone(&state.db);
    blocking(move || {
        let sources = db.fix_sources(None)?;
        let skip = ignores(&db)?.remove(&fix_key(fix)).unwrap_or_default();
        let mut total = 0u32;
        let mut rows = Vec::new();
        let mut pairs = Vec::new();
        for s in sources.iter().filter(|s| !skip.contains(&s.id)) {
            let changes = suggest(fix, &input(s));
            if changes.is_empty() {
                continue;
            }
            total = total.saturating_add(1);
            pairs.extend(changes.iter().map(|c| (s.id, edit_field(c.field))));
            if rows.len() < PREVIEW_ROWS {
                #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
                rows.push(FixPreviewRow {
                    track_id: s.id as f64,
                    title: s.title.clone(),
                    artist: s.artist.clone(),
                    changes,
                });
            }
        }
        let locked_skipped = db.locked_count(&pairs)?;
        Ok(FixPreview {
            total,
            rows,
            locked_skipped,
        })
    })
    .await
}

fn ids(track_ids: Vec<f64>) -> Result<Vec<i64>, ApiError> {
    if track_ids.is_empty() || track_ids.len() > MAX_EDIT_TRACKS {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "track count out of range",
        ));
    }
    track_ids.into_iter().map(track_id).collect()
}

/// Applies `fix` to the given tracks (suggestions recomputed from the current tags) as one
/// undoable write job (backup first). `all` = every track the fix finds, ignoring `track_ids`.
#[tauri::command]
#[specta::specta]
pub(crate) fn fixes_apply(
    state: State<'_, AppState>,
    fix: FixId,
    track_ids: Vec<f64>,
    all: bool,
) -> Result<u32, ApiError> {
    let chosen = if all { None } else { Some(ids(track_ids)?) };
    let db = Arc::clone(&state.db);
    let cell = Arc::clone(&state.fix_scan);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::SmartFix,
            cf_jobs::JobMode::Write,
            "jobs.fixApply",
            move |ctx| {
                let failed = |e: cf_db::DbError| cf_jobs::JobError::failed("errors.edit_failed", e);
                let sources = db.fix_sources(chosen.as_deref()).map_err(failed)?;
                let skip = if chosen.is_none() {
                    ignores(&db)
                        .map_err(failed)?
                        .remove(&fix_key(fix))
                        .unwrap_or_default()
                } else {
                    HashSet::new()
                };
                let values: Vec<FixValue> = sources
                    .iter()
                    .filter(|s| !skip.contains(&s.id))
                    .flat_map(|s| {
                        suggest(fix, &input(s))
                            .into_iter()
                            .map(move |c| (s.id, edit_field(c.field), c.new))
                    })
                    .collect();
                ctx.checkpoint()?;
                let applied = db
                    .apply_fix_values(&values, now_ms(), &|| ctx.checkpoint().is_err())
                    .map_err(|e| match e {
                        cf_db::DbError::Cancelled => cf_jobs::JobError::Cancelled,
                        other => failed(other),
                    })?;
                tracing::info!(
                    changed = applied.changes,
                    locked_skipped = applied.locked_skipped,
                    "smart fix applied"
                );
                // Counts are stale now; the UI rescans after the job.
                cell.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .scanned_at = None;
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// Ignores (or stops ignoring) a fix for the given tracks. Returns how many changed.
#[tauri::command]
#[specta::specta]
pub(crate) async fn fixes_ignore(
    state: State<'_, AppState>,
    fix: FixId,
    track_ids: Vec<f64>,
    ignored: bool,
) -> Result<u32, ApiError> {
    let ids = ids(track_ids)?;
    let key = fix_key(fix);
    exclusive(&state, move |db| db.set_fix_ignored(&key, &ids, ignored))
        .await
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Forgets every "ignore" of a fix.
#[tauri::command]
#[specta::specta]
pub(crate) async fn fixes_reset_ignores(
    state: State<'_, AppState>,
    fix: FixId,
) -> Result<u32, ApiError> {
    let key = fix_key(fix);
    exclusive(&state, move |db| db.clear_fix_ignores(&key))
        .await
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

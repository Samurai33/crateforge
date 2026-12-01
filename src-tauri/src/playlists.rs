//! Playlists, folders and smartlists (PL-01/02/06/08). Thin commands over `cf_db::playlists` and
//! `cf_db::smart`; writes take the global write lock without waiting (`busy` while a write job
//! runs). Large membership changes and emptying "Recently deleted" back up the library first.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::{
    library::TrackQuery,
    playlists::{DeletedList, ListKind, ListNode, MAX_ENTRIES},
    smart::{SmartFieldInfo, SmartRules},
};
use tauri::State;

use crate::{
    commands::{blocking, exclusive, exclusive_backed, exclusive_tracks, track_id},
    state::AppState,
};

/// List ids cross IPC as JS numbers, like track ids.
fn id(v: f64) -> Result<i64, ApiError> {
    track_id(v).map_err(|_| ApiError::new(ErrorCode::InvalidInput, "invalid list id"))
}

fn name_ok(name: &str) -> Result<(), ApiError> {
    if name.len() > 1024 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "name too long"));
    }
    Ok(())
}

fn too_many() -> ApiError {
    ApiError::new(ErrorCode::InvalidInput, "too many tracks")
}

/// Live lists in tree order (parents first, siblings in order).
#[tauri::command]
#[specta::specta]
pub(crate) async fn lists_tree(state: State<'_, AppState>) -> Result<Vec<ListNode>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.lists()).await
}

/// Creates a folder, playlist or smartlist inside `parent` (a folder) or at the top level.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_create(
    state: State<'_, AppState>,
    parent: Option<f64>,
    name: String,
    kind: ListKind,
) -> Result<f64, ApiError> {
    let parent = parent.map(id).transpose()?;
    name_ok(&name)?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive(&state, move |db| {
        db.create_list(parent, &name, kind, now_ms())
    })
    .await
    .map(|id| id as f64)
}

/// Creates (`list = None`) or updates a smartlist's name and rules as one undoable action.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_save_smart(
    state: State<'_, AppState>,
    list: Option<f64>,
    parent: Option<f64>,
    name: String,
    rules: SmartRules,
) -> Result<f64, ApiError> {
    let list = list.map(id).transpose()?;
    let parent = parent.map(id).transpose()?;
    name_ok(&name)?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive(&state, move |db| {
        db.save_smart(list, parent, &name, &rules, now_ms())
    })
    .await
    .map(|id| id as f64)
}

/// Creates a playlist holding `track_ids` (one undoable action). Returns its id.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_create_with_tracks(
    state: State<'_, AppState>,
    parent: Option<f64>,
    name: String,
    track_ids: Vec<f64>,
) -> Result<f64, ApiError> {
    let parent = parent.map(id).transpose()?;
    name_ok(&name)?;
    if track_ids.len() > MAX_ENTRIES {
        return Err(too_many());
    }
    let tracks = track_ids
        .into_iter()
        .map(track_id)
        .collect::<Result<Vec<_>, _>>()?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive_tracks(&state, tracks.len(), move |db| {
        db.create_playlist_with(parent, &name, &tracks, now_ms())
    })
    .await
    .map(|id| id as f64)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn list_rename(
    state: State<'_, AppState>,
    list: f64,
    name: String,
) -> Result<(), ApiError> {
    let list = id(list)?;
    name_ok(&name)?;
    exclusive(&state, move |db| db.rename_list(list, &name, now_ms())).await
}

/// Moves a list into `parent` (a folder; `None` = top level) at `index` among its children.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_move(
    state: State<'_, AppState>,
    list: f64,
    parent: Option<f64>,
    index: u32,
) -> Result<(), ApiError> {
    let list = id(list)?;
    let parent = parent.map(id).transpose()?;
    exclusive(&state, move |db| {
        db.move_list(list, parent, index, now_ms())
    })
    .await
}

/// Moves a list and everything in it to "Recently deleted" (undoable; kept 30 days).
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_delete(state: State<'_, AppState>, list: f64) -> Result<(), ApiError> {
    let list = id(list)?;
    exclusive(&state, move |db| db.delete_list(list, now_ms())).await
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn list_restore(state: State<'_, AppState>, list: f64) -> Result<(), ApiError> {
    let list = id(list)?;
    exclusive(&state, move |db| db.restore_list(list, now_ms())).await
}

/// "Recently deleted", newest first.
#[tauri::command]
#[specta::specta]
pub(crate) async fn lists_deleted(
    state: State<'_, AppState>,
) -> Result<Vec<DeletedList>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.deleted_lists()).await
}

/// Empties "Recently deleted" for good (not undoable; the library is backed up first).
#[tauri::command]
#[specta::specta]
pub(crate) async fn lists_purge(state: State<'_, AppState>) -> Result<u32, ApiError> {
    exclusive_backed(&state, "jobs.listsPurge", move |db| db.purge_deleted(None))
        .await
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Copies a playlist or smartlist (next to it) under `name`. Returns the new id.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_duplicate(
    state: State<'_, AppState>,
    list: f64,
    name: String,
) -> Result<f64, ApiError> {
    let list = id(list)?;
    name_ok(&name)?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive(&state, move |db| db.duplicate_list(list, &name, now_ms()))
        .await
        .map(|id| id as f64)
}

/// "Duplicate as playlist": a normal playlist with a smartlist's current tracks. Returns its id.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_freeze(
    state: State<'_, AppState>,
    list: f64,
    name: String,
) -> Result<f64, ApiError> {
    let list = id(list)?;
    name_ok(&name)?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive(&state, move |db| db.freeze_list(list, &name, now_ms()))
        .await
        .map(|id| id as f64)
}

/// Adds tracks to a playlist before position `at` (end when `None`). Returns how many.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_add_tracks(
    state: State<'_, AppState>,
    list: f64,
    track_ids: Vec<f64>,
    at: Option<u32>,
) -> Result<u32, ApiError> {
    let list = id(list)?;
    if track_ids.is_empty() || track_ids.len() > MAX_ENTRIES {
        return Err(too_many());
    }
    let tracks = track_ids
        .into_iter()
        .map(track_id)
        .collect::<Result<Vec<_>, _>>()?;
    exclusive_tracks(&state, tracks.len(), move |db| {
        db.add_to_list(list, &tracks, at, now_ms())
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Which of `track_ids` the playlist already holds (to ask "skip or add again" before adding).
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_has_tracks(
    state: State<'_, AppState>,
    list: f64,
    track_ids: Vec<f64>,
) -> Result<Vec<f64>, ApiError> {
    let list = id(list)?;
    if track_ids.len() > MAX_ENTRIES {
        return Err(too_many());
    }
    let tracks = track_ids
        .into_iter()
        .map(track_id)
        .collect::<Result<Vec<_>, _>>()?;
    let db = std::sync::Arc::clone(&state.db);
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    blocking(move || {
        db.tracks_in_list(list, &tracks)
            .map(|v| v.into_iter().map(|id| id as f64).collect())
    })
    .await
}

/// Removes the entries at `positions` (0-based, as in the playlist's own order).
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_remove_entries(
    state: State<'_, AppState>,
    list: f64,
    positions: Vec<u32>,
) -> Result<u32, ApiError> {
    let list = id(list)?;
    if positions.is_empty() || positions.len() > MAX_ENTRIES {
        return Err(too_many());
    }
    exclusive_tracks(&state, positions.len(), move |db| {
        db.remove_from_list(list, &positions, now_ms())
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Moves the entries at `positions` to before position `before` (manual order).
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_move_entries(
    state: State<'_, AppState>,
    list: f64,
    positions: Vec<u32>,
    before: u32,
) -> Result<(), ApiError> {
    let list = id(list)?;
    if positions.is_empty() || positions.len() > MAX_ENTRIES {
        return Err(too_many());
    }
    exclusive_tracks(&state, positions.len(), move |db| {
        db.move_in_list(list, &positions, before, now_ms())
    })
    .await
}

/// Removes repeated tracks, keeping each one's first entry. Returns how many entries went.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_dedupe(state: State<'_, AppState>, list: f64) -> Result<u32, ApiError> {
    let list = id(list)?;
    exclusive(&state, move |db| db.dedupe_list(list, now_ms()))
        .await
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Playlist positions of the rows at grid positions `[start, end)` (the grid selects by row).
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_entries_at(
    state: State<'_, AppState>,
    query: TrackQuery,
    ranges: Vec<(u32, u32)>,
) -> Result<Vec<u32>, ApiError> {
    if ranges.len() > 100_000 || query.search.as_ref().is_some_and(|s| s.len() > 500) {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "selection too large",
        ));
    }
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || {
        db.entries_at(&query, &ranges).map(|v| {
            v.into_iter()
                .filter_map(|p| u32::try_from(p).ok())
                .collect()
        })
    })
    .await
}

/// Smartlist fields with their operators, for the rule editor.
#[tauri::command]
#[specta::specta]
pub(crate) fn smart_fields() -> Vec<SmartFieldInfo> {
    cf_db::smart::fields()
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn list_rules(
    state: State<'_, AppState>,
    list: f64,
) -> Result<SmartRules, ApiError> {
    let list = id(list)?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.list_rules(list)).await
}

/// Saves a smartlist's rules (checked: fields, values, references, no cycles). Undoable.
#[tauri::command]
#[specta::specta]
pub(crate) async fn list_set_rules(
    state: State<'_, AppState>,
    list: f64,
    rules: SmartRules,
) -> Result<(), ApiError> {
    let list = id(list)?;
    exclusive(&state, move |db| db.set_list_rules(list, &rules, now_ms())).await
}

/// How many tracks a rule set matches now (editor preview; nothing saved). `list` is the
/// smartlist being edited, so a reference back to it is reported as a cycle.
#[tauri::command]
#[specta::specta]
pub(crate) async fn smart_count(
    state: State<'_, AppState>,
    list: Option<f64>,
    rules: SmartRules,
) -> Result<u32, ApiError> {
    let list = list.map(id).transpose()?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.count_rules(list, &rules)).await
}

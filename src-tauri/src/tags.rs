//! Custom tags & categories (TAG-03). Thin commands over `cf_db::tags`; writes take the global
//! write lock without waiting (`busy` while a write job runs), like undo/redo.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use cf_core::{ApiError, ErrorCode, color::TrackColor, time::now_ms};
use cf_db::tags::TagCategory;
use tauri::State;

use crate::{
    commands::{blocking, exclusive, exclusive_backed, exclusive_tracks, track_id},
    state::AppState,
};

/// Ids of tags and categories cross IPC as JS numbers, like track ids.
fn id(v: f64) -> Result<i64, ApiError> {
    track_id(v).map_err(|_| ApiError::new(ErrorCode::InvalidInput, "invalid id"))
}

fn name_ok(name: &str) -> Result<(), ApiError> {
    if name.len() > 1024 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "name too long"));
    }
    Ok(())
}

/// Every category with its tags and track counts.
#[tauri::command]
#[specta::specta]
pub(crate) async fn tags_list(state: State<'_, AppState>) -> Result<Vec<TagCategory>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.tags()).await
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_category_create(
    state: State<'_, AppState>,
    name: String,
    color: Option<TrackColor>,
) -> Result<f64, ApiError> {
    name_ok(&name)?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive(&state, move |db| db.create_category(&name, color))
        .await
        .map(|id| id as f64)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_category_update(
    state: State<'_, AppState>,
    category: f64,
    name: String,
    color: Option<TrackColor>,
) -> Result<(), ApiError> {
    let category = id(category)?;
    name_ok(&name)?;
    exclusive(&state, move |db| db.update_category(category, &name, color)).await
}

/// Deletes a category with its tags and their assignments. Not undoable: the UI confirms first
/// and the library is backed up before the delete (SYS-01).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_category_delete(
    state: State<'_, AppState>,
    category: f64,
) -> Result<(), ApiError> {
    let category = id(category)?;
    exclusive_backed(&state, "jobs.tagDelete", move |db| {
        db.delete_category(category)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_create(
    state: State<'_, AppState>,
    category: f64,
    name: String,
) -> Result<f64, ApiError> {
    let category = id(category)?;
    name_ok(&name)?;
    #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
    exclusive(&state, move |db| db.create_tag(category, &name))
        .await
        .map(|id| id as f64)
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_rename(
    state: State<'_, AppState>,
    tag: f64,
    name: String,
) -> Result<(), ApiError> {
    let tag = id(tag)?;
    name_ok(&name)?;
    exclusive(&state, move |db| db.rename_tag(tag, &name)).await
}

/// Deletes a tag and its assignments. Not undoable: the UI confirms first and the library is
/// backed up before the delete (SYS-01).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tag_delete(state: State<'_, AppState>, tag: f64) -> Result<(), ApiError> {
    let tag = id(tag)?;
    exclusive_backed(&state, "jobs.tagDelete", move |db| db.delete_tag(tag)).await
}

/// Adds (`on`) or removes a tag on tracks, as one undoable action. Returns tracks changed.
#[tauri::command]
#[specta::specta]
pub(crate) async fn tracks_set_tag(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    tag: f64,
    on: bool,
) -> Result<u32, ApiError> {
    let tag = id(tag)?;
    if track_ids.is_empty() || track_ids.len() > cf_db::edit::MAX_EDIT_TRACKS {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "track count out of range",
        ));
    }
    let ids = track_ids
        .into_iter()
        .map(track_id)
        .collect::<Result<Vec<_>, _>>()?;
    exclusive_tracks(&state, ids.len(), move |db| {
        db.set_tag(&ids, tag, on, now_ms())
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

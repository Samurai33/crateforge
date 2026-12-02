//! Genre & artist cleanup screens (FIX-05/06): values with counts and merge suggestions, then
//! rename / merge / clear, lock, and copy to custom tags.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::collections::HashSet;

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::{
    cleanup::{MAX_VALUES, is_cleanup_field},
    edit::EditField,
};
use cf_tags::cleanup::{MergeGroup, suggest_merges};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::{
    commands::{blocking, exclusive, exclusive_tracks},
    state::AppState,
};

/// Longest value accepted back from the webview (stored values are ≤ 512 chars).
const MAX_VALUE_BYTES: usize = 4096;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FieldValue {
    pub value: String,
    pub tracks: u32,
    pub locked: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CleanupData {
    /// Every distinct value, most tracks first.
    pub values: Vec<FieldValue>,
    /// Values that look like spellings of the same thing.
    pub groups: Vec<MergeGroup>,
}

fn check_field(field: EditField) -> Result<(), ApiError> {
    if is_cleanup_field(field) {
        Ok(())
    } else {
        Err(ApiError::new(
            ErrorCode::InvalidInput,
            "field can't be cleaned up",
        ))
    }
}

fn check_values(values: &[String]) -> Result<(), ApiError> {
    if values.is_empty()
        || values.len() > MAX_VALUES
        || values.iter().any(|v| v.len() > MAX_VALUE_BYTES)
    {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "values out of range",
        ));
    }
    Ok(())
}

/// Tracks carrying one of `values` in any of `fields` (decides whether to back up first).
async fn affected(
    state: &State<'_, AppState>,
    fields: Vec<EditField>,
    values: &[String],
) -> Result<usize, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    let wanted: HashSet<String> = values.iter().cloned().collect();
    blocking(move || {
        let mut n = 0usize;
        for f in fields {
            n += db
                .field_values(f)?
                .into_iter()
                .filter(|(v, _)| wanted.contains(v))
                .map(|(_, c)| c as usize)
                .sum::<usize>();
        }
        Ok(n)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn cleanup_values(
    state: State<'_, AppState>,
    field: EditField,
) -> Result<CleanupData, ApiError> {
    check_field(field)?;
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || {
        let values = db.field_values(field)?;
        let locked = db.value_locks(field)?;
        let locked: HashSet<String> = locked.into_iter().collect();
        let groups = suggest_merges(&values, &locked);
        let values = values
            .into_iter()
            .map(|(value, tracks)| FieldValue {
                locked: locked.contains(&value),
                value,
                tracks,
            })
            .collect();
        Ok(CleanupData { values, groups })
    })
    .await
}

/// Renames / merges `from` into `to` (`None` or blank = clear the field) in `field` and the
/// `also` fields, as one undoable action (backed up first when many tracks change). Returns how
/// many track fields changed.
#[tauri::command]
#[specta::specta]
pub(crate) async fn cleanup_rename(
    state: State<'_, AppState>,
    field: EditField,
    also: Vec<EditField>,
    from: Vec<String>,
    to: Option<String>,
) -> Result<u32, ApiError> {
    check_field(field)?;
    check_values(&from)?;
    if to.as_ref().is_some_and(|t| t.len() > MAX_VALUE_BYTES) || also.len() > 5 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "value too long"));
    }
    let mut fields = vec![field];
    for f in also {
        check_field(f)?;
        if !fields.contains(&f) {
            fields.push(f);
        }
    }
    let n = affected(&state, fields.clone(), &from).await?;
    exclusive_tracks(&state, n, move |db| {
        db.rename_values(&fields, &from, to.as_deref(), now_ms())
    })
    .await
    .map(|r| r.changes)
}

/// How many of the field values a rename/merge would change are locked and will be skipped
/// (SAFE-08), shown before the user applies it.
#[tauri::command]
#[specta::specta]
pub(crate) async fn cleanup_locked_count(
    state: State<'_, AppState>,
    field: EditField,
    also: Vec<EditField>,
    from: Vec<String>,
) -> Result<u32, ApiError> {
    check_field(field)?;
    check_values(&from)?;
    if also.len() > 5 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "too many fields"));
    }
    let mut fields = vec![field];
    for f in also {
        check_field(f)?;
        if !fields.contains(&f) {
            fields.push(f);
        }
    }
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.rename_locked_count(&fields, &from)).await
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn cleanup_lock(
    state: State<'_, AppState>,
    field: EditField,
    values: Vec<String>,
    locked: bool,
) -> Result<(), ApiError> {
    check_field(field)?;
    check_values(&values)?;
    exclusive(&state, move |db| db.set_value_locks(field, &values, locked)).await
}

/// Copies values into custom tags of `category` (created if needed). Returns tracks tagged.
#[tauri::command]
#[specta::specta]
pub(crate) async fn cleanup_to_tags(
    state: State<'_, AppState>,
    field: EditField,
    values: Vec<String>,
    category: String,
) -> Result<u32, ApiError> {
    check_field(field)?;
    check_values(&values)?;
    if category.len() > MAX_VALUE_BYTES {
        return Err(ApiError::new(ErrorCode::InvalidInput, "name too long"));
    }
    let n = affected(&state, vec![field], &values).await?;
    exclusive_tracks(&state, n, move |db| {
        db.values_to_tags(field, &values, &category, now_ms())
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

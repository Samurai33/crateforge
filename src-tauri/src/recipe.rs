//! Edit recipes (TAG-10): run a list of steps over the selected tracks, preview the exact result
//! (a rolled-back dry run), apply as one undoable write job.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use cf_core::{ApiError, time::now_ms};
use cf_db::{
    edit::EditField,
    recipe::{RecipeAction, RecipePreview, TrackOps},
};
use cf_tags::recipe::{RecipeField, RecipeStep, Record, TrackAction, run, validate};
use tauri::State;

use crate::{
    commands::{exclusive, ids_from, track_id},
    state::AppState,
};

fn edit_field(f: RecipeField) -> EditField {
    match f {
        RecipeField::Title => EditField::Title,
        RecipeField::Artist => EditField::Artist,
        RecipeField::Remixer => EditField::Remixer,
        RecipeField::Album => EditField::Album,
        RecipeField::AlbumArtist => EditField::AlbumArtist,
        RecipeField::Label => EditField::Label,
        RecipeField::Genre => EditField::Genre,
        RecipeField::Composer => EditField::Composer,
        RecipeField::Grouping => EditField::Grouping,
        RecipeField::Comment => EditField::Comment,
        RecipeField::Year => EditField::Year,
        RecipeField::TrackNo => EditField::TrackNo,
        RecipeField::DiscNo => EditField::DiscNo,
        RecipeField::Bpm => EditField::Bpm,
        RecipeField::Rating => EditField::Rating,
        RecipeField::Energy => EditField::Energy,
    }
}

fn check(steps: &[RecipeStep]) -> Result<(), ApiError> {
    validate(steps).map_err(|e| ApiError::new(cf_core::ErrorCode::InvalidInput, e.to_string()))
}

/// A tag / category id from the webview.
fn tag_id(id: f64) -> cf_db::Result<i64> {
    track_id(id).map_err(|_| cf_db::DbError::Invalid("invalid tag id"))
}

fn action(a: TrackAction) -> cf_db::Result<RecipeAction> {
    Ok(match a {
        TrackAction::AddTags { category, names } => RecipeAction::AddTags { category, names },
        TrackAction::ReplaceTag { from, to } => RecipeAction::ReplaceTag {
            from: tag_id(from)?,
            to: tag_id(to)?,
        },
        TrackAction::ClearTags { category } => RecipeAction::ClearTags {
            category: category.map(tag_id).transpose()?,
        },
        TrackAction::MarkIncoming(on) => RecipeAction::MarkIncoming(on),
        TrackAction::RemoveFromPlaylists => RecipeAction::RemoveFromPlaylists,
        TrackAction::DateAddedFromFile => RecipeAction::DateAddedFromFile,
    })
}

/// Same value? Numbers compare as numbers (`124.0` stored, `124` computed).
fn same(field: RecipeField, a: Option<&str>, b: Option<&str>) -> bool {
    if field.is_text() {
        return a == b;
    }
    let num = |v: Option<&str>| v.and_then(|s| s.parse::<f64>().ok());
    match (num(a), num(b)) {
        (Some(x), Some(y)) => (x - y).abs() < 1e-9,
        _ => a == b,
    }
}

/// Runs the steps over every track and keeps what changes.
fn plan(db: &cf_db::Db, ids: &[i64], steps: &[RecipeStep]) -> cf_db::Result<Vec<TrackOps>> {
    let fields: Vec<EditField> = RecipeField::ALL.iter().map(|f| edit_field(*f)).collect();
    let rows = db.recipe_values(ids, &fields)?;
    let mut ops = Vec::with_capacity(rows.len());
    for (id, values) in rows {
        let mut rec = Record::default();
        for (slot, v) in rec.0.iter_mut().zip(values) {
            *slot = v;
        }
        let before = rec.clone();
        let actions = run(steps, &mut rec);
        let changed: Vec<(EditField, Option<String>)> = RecipeField::ALL
            .iter()
            .filter(|f| !same(**f, before.get(**f), rec.get(**f)))
            .map(|f| (edit_field(*f), rec.get(*f).map(str::to_owned)))
            .collect();
        if changed.is_empty() && actions.is_empty() {
            continue;
        }
        ops.push(TrackOps {
            id,
            fields: changed,
            actions: actions
                .into_iter()
                .map(action)
                .collect::<cf_db::Result<_>>()?,
        });
    }
    Ok(ops)
}

/// What the recipe would change, exactly (computed in a transaction that is rolled back).
#[tauri::command]
#[specta::specta]
pub(crate) async fn recipe_preview(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    steps: Vec<RecipeStep>,
) -> Result<RecipePreview, ApiError> {
    let ids = ids_from(track_ids)?;
    check(&steps)?;
    exclusive(&state, move |db| {
        let ops = plan(db, &ids, &steps)?;
        db.preview_recipe(&ops, now_ms())
    })
    .await
}

/// Applies the recipe as one undoable action, in a write job (backup first). Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn recipe_apply(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    steps: Vec<RecipeStep>,
) -> Result<u32, ApiError> {
    let ids = ids_from(track_ids)?;
    check(&steps)?;
    let db = std::sync::Arc::clone(&state.db);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::SmartFix,
            cf_jobs::JobMode::Write,
            "jobs.recipe",
            move |ctx| {
                let failed = |e: cf_db::DbError| match e {
                    cf_db::DbError::Cancelled => cf_jobs::JobError::Cancelled,
                    other => cf_jobs::JobError::failed("errors.edit_failed", other),
                };
                let ops = plan(&db, &ids, &steps).map_err(failed)?;
                ctx.checkpoint()?;
                let applied = db
                    .apply_recipe(&ops, now_ms(), &|| ctx.checkpoint().is_err())
                    .map_err(failed)?;
                tracing::info!(
                    changed = applied.changes,
                    locked_skipped = applied.locked_skipped,
                    "recipe applied"
                );
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

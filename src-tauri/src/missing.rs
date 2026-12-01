//! Missing files, Relocate and drive remap (LIB-08/14). Thin commands: the matching lives in
//! `cf_scan::{relocate, remap}`, the writes in `cf_db::files`.
//!
//! Paths never come from the webview: folders come from the native picker (and become approved
//! roots), Relocate proposals stay in Rust and the UI only sends back the track ids to apply.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::{collections::HashSet, sync::Arc};

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_jobs::{JobError, JobKind, JobMode};
use cf_scan::remap::{self, RemapRule};
use serde::Serialize;
use specta::Type;
use tauri::State;
use tauri_specta::Event as _;

use crate::{
    commands::{blocking, pick_folder, track_id},
    events::RelocatePlanReady,
    state::AppState,
};

/// One drive remap rule as the UI shows it.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemapRuleInfo {
    pub(crate) from: String,
    pub(crate) to: String,
}

/// One proposed relocation, for the review dialog.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RelocateItem {
    pub(crate) track_id: f64,
    pub(crate) title: Option<String>,
    pub(crate) artist: Option<String>,
    pub(crate) old_path: String,
    pub(crate) new_path: String,
    /// Name and size matched (otherwise the name alone, as the only candidate).
    pub(crate) exact: bool,
}

/// Checks every track's file and updates the missing flags (LIB-08). Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn library_check_missing(state: State<'_, AppState>) -> Result<u32, ApiError> {
    start_check(&state)
}

pub(crate) fn start_check(state: &AppState) -> Result<u32, ApiError> {
    let db = Arc::clone(&state.db);
    let roots = Arc::clone(&state.roots);
    let rules = state
        .remaps
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    state
        .jobs
        .spawn(
            JobKind::ScanFolder,
            JobMode::Write,
            "jobs.checkMissing",
            move |ctx| {
                crate::state::refresh_roots(&db, &roots);
                let policy = roots
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                let tracks = db
                    .track_paths(false)
                    .map_err(|e| JobError::failed("errors.internal", e))?;
                let total = u32::try_from(tracks.len()).unwrap_or(u32::MAX);
                ctx.progress(0, total, Some("jobs.phase.checking"));
                let cancelled = || ctx.checkpoint().is_err();
                let flags = cf_scan::relocate::check_missing(&tracks, &policy, &rules, &cancelled)
                    .ok_or(JobError::Cancelled)?;
                let changed = db
                    .set_missing_flags(&flags)
                    .map_err(|e| JobError::failed("errors.internal", e))?;
                ctx.progress(total, total, Some("jobs.phase.checking"));
                tracing::info!(
                    checked = flags.len(),
                    changed,
                    "missing-file check finished"
                );
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// Asks for a folder, then looks there for the missing tracks (job). `relocatePlanReady` fires
/// with the number of matches; fetch them with `libraryRelocatePlan`. `None` = dialog cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_relocate_scan(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<u32>, ApiError> {
    let Some(folder) = pick_folder(app.clone()).await? else {
        return Ok(None);
    };
    let root = approve(&state, &folder)?;
    let db = Arc::clone(&state.db);
    let plan = Arc::clone(&state.relocate_plan);
    let id = state
        .jobs
        .spawn(
            JobKind::ScanFolder,
            JobMode::Read,
            "jobs.relocateScan",
            move |ctx| {
                let missing = db
                    .track_paths(true)
                    .map_err(|e| JobError::failed("errors.internal", e))?;
                let progress = |n: usize| {
                    ctx.progress(
                        u32::try_from(n).unwrap_or(u32::MAX),
                        0,
                        Some("jobs.phase.scanning"),
                    );
                };
                let proposals =
                    cf_scan::relocate::find(&missing, &root, progress, || ctx.checkpoint().is_ok());
                ctx.checkpoint()?;
                let count = u32::try_from(proposals.len()).unwrap_or(u32::MAX);
                *plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = proposals;
                if let Err(e) = (RelocatePlanReady { count }).emit(&app) {
                    tracing::warn!(error = %e, "failed to emit relocate plan");
                }
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Some(id))
}

/// The proposals of the last Relocate scan, for review.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_relocate_plan(
    state: State<'_, AppState>,
) -> Result<Vec<RelocateItem>, ApiError> {
    let plan = state
        .relocate_plan
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let db = Arc::clone(&state.db);
    blocking(move || {
        let ids: Vec<i64> = plan.iter().map(|p| p.track_id).collect();
        let briefs: std::collections::HashMap<i64, cf_db::files::TrackBrief> = db
            .track_briefs(&ids)?
            .into_iter()
            .map(|b| (b.id, b))
            .collect();
        #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
        let items = plan
            .iter()
            .filter_map(|p| {
                let b = briefs.get(&p.track_id)?;
                Some(RelocateItem {
                    track_id: p.track_id as f64,
                    title: b.title.clone(),
                    artist: b.artist.clone(),
                    old_path: b.path.clone(),
                    new_path: p.new_path.clone(),
                    exact: p.confidence == cf_scan::relocate::Confidence::NameAndSize,
                })
            })
            .collect();
        Ok(items)
    })
    .await
}

/// Applies the chosen proposals (by track id) as one undoable action. Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn library_relocate_apply(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
) -> Result<u32, ApiError> {
    if track_ids.len() > 1_000_000 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "too many tracks"));
    }
    let chosen: HashSet<i64> = track_ids
        .into_iter()
        .map(track_id)
        .collect::<Result<_, _>>()?;
    let db = Arc::clone(&state.db);
    let plan = Arc::clone(&state.relocate_plan);
    let roots = Arc::clone(&state.roots);
    state
        .jobs
        .spawn(
            JobKind::FileOps,
            JobMode::Write,
            "jobs.relocate",
            move |_ctx| {
                let proposals = plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                let policy = roots
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                // Re-check right before writing: the file must still be there, inside a root.
                let moves: Vec<cf_db::files::Move> = proposals
                    .iter()
                    .filter(|p| chosen.contains(&p.track_id))
                    .filter(|p| policy.check(&p.new_path).is_ok())
                    .map(|p| cf_db::files::Move {
                        track_id: p.track_id,
                        new_path: p.new_path.clone(),
                    })
                    .collect();
                let done = db
                    .relocate(&moves, now_ms())
                    .map_err(|e| JobError::failed("errors.relocate_failed", e))?;
                plan.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .retain(|p| !chosen.contains(&p.track_id));
                tracing::info!(done, "relocate applied");
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// Current drive remap rules.
#[tauri::command]
#[specta::specta]
pub(crate) fn library_remaps(state: State<'_, AppState>) -> Vec<RemapRuleInfo> {
    rules_info(&state)
}

/// Adds (or replaces) a rule: files stored under `from` are opened under a folder the user picks
/// now. Then re-checks missing files. `None` = dialog cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_remap_add(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    from: String,
) -> Result<Option<Vec<RemapRuleInfo>>, ApiError> {
    let from = remap::normalize(&from).ok_or_else(|| {
        ApiError::new(
            ErrorCode::InvalidInput,
            "Enter the old location as a full path.",
        )
    })?;
    let Some(folder) = pick_folder(app).await? else {
        return Ok(None);
    };
    approve(&state, &folder)?;
    let to = cf_scan::walk::path_key(&folder)
        .and_then(|k| remap::normalize(&k))
        .ok_or_else(|| ApiError::new(ErrorCode::PathNotAllowed, "Folder not allowed."))?;
    let mut rules = current_rules(&state);
    rules.retain(|r| !r.from.eq_ignore_ascii_case(&from));
    rules.push(RemapRule { from, to });
    save_and_recheck(&state, rules)?;
    Ok(Some(rules_info(&state)))
}

/// Removes the rule for `from`, then re-checks missing files.
#[tauri::command]
#[specta::specta]
pub(crate) fn library_remap_remove(
    state: State<'_, AppState>,
    from: String,
) -> Result<Vec<RemapRuleInfo>, ApiError> {
    let mut rules = current_rules(&state);
    let before = rules.len();
    rules.retain(|r| r.from != from);
    if rules.len() != before {
        save_and_recheck(&state, rules)?;
    }
    Ok(rules_info(&state))
}

/// The folder all missing tracks share (to prefill "old location"), if any.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_missing_prefix(
    state: State<'_, AppState>,
) -> Result<Option<String>, ApiError> {
    let db = Arc::clone(&state.db);
    blocking(move || {
        let missing = db.track_paths(true)?;
        Ok(common_folder(missing.iter().map(|t| t.path.as_str())))
    })
    .await
}

/// Tracks whose file is in a folder that isn't an approved library root (typically after
/// importing another app's library): they can't be played or checked until a folder is approved.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OutsideRoots {
    pub(crate) count: u32,
    /// The folder they all share, to name in the hint (`None` when they share none).
    pub(crate) folder: Option<String>,
}

type Roots = Arc<std::sync::Mutex<cf_scan::PathPolicy>>;

fn outside_roots(db: &cf_db::Db, roots: &Roots) -> cf_db::Result<OutsideRoots> {
    let paths = db.track_paths(false)?;
    let policy = roots
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let outside: Vec<&str> = paths
        .iter()
        .map(|t| t.path.as_str())
        .filter(|p| !p.starts_with("stream:") && !policy.contains_lexically(p))
        .collect();
    Ok(OutsideRoots {
        count: u32::try_from(outside.len()).unwrap_or(u32::MAX),
        folder: common_folder(outside.iter().copied()),
    })
}

/// How many tracks live outside the approved folders, and the folder they share.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_outside_roots(
    state: State<'_, AppState>,
) -> Result<OutsideRoots, ApiError> {
    let (db, roots) = (Arc::clone(&state.db), Arc::clone(&state.roots));
    blocking(move || outside_roots(&db, &roots)).await
}

/// Asks the user for a music folder (native dialog) and approves it as a library root without
/// importing it, so already-imported tracks there can play. `None` = dialog cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn library_approve_folder(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Option<OutsideRoots>, ApiError> {
    let Some(folder) = pick_folder(app).await? else {
        return Ok(None);
    };
    approve(&state, &folder)?;
    let (db, roots) = (Arc::clone(&state.db), Arc::clone(&state.roots));
    blocking(move || outside_roots(&db, &roots)).await.map(Some)
}

fn approve(state: &AppState, folder: &std::path::Path) -> Result<cf_scan::GuardedPath, ApiError> {
    state.approve_root(folder).map_err(|e| {
        tracing::warn!(error = %e, "folder not approved");
        ApiError::new(
            ErrorCode::PathNotAllowed,
            "This folder can't be used as a library folder.",
        )
    })?;
    state
        .roots
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .check(folder)
        .map_err(|_| ApiError::new(ErrorCode::PathNotAllowed, "Folder not allowed."))
}

fn current_rules(state: &AppState) -> Vec<RemapRule> {
    state
        .remaps
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn rules_info(state: &AppState) -> Vec<RemapRuleInfo> {
    current_rules(state)
        .into_iter()
        .map(|r| RemapRuleInfo {
            from: r.from,
            to: r.to,
        })
        .collect()
}

fn save_and_recheck(state: &AppState, rules: Vec<RemapRule>) -> Result<(), ApiError> {
    state.set_remaps(rules).map_err(|e| {
        tracing::warn!(error = %e, "saving remap rules failed");
        ApiError::internal("saving remap rules failed")
    })?;
    // The rules change which files exist; refresh the flags (a failure here isn't fatal).
    if let Err(e) = start_check(state) {
        tracing::warn!(error = %e.message, "missing-file check not started");
    }
    Ok(())
}

/// Longest folder prefix shared by every path (whole components), e.g. `E:/Music`.
fn common_folder<'a>(mut paths: impl Iterator<Item = &'a str>) -> Option<String> {
    let first = paths.next()?;
    let mut common: Vec<&str> = first.split('/').collect();
    common.pop(); // the file name
    for p in paths {
        let parts: Vec<&str> = p.split('/').collect();
        let shared = common
            .iter()
            .zip(parts.iter().take(parts.len().saturating_sub(1)))
            .take_while(|(a, b)| a.eq_ignore_ascii_case(b))
            .count();
        common.truncate(shared);
        if common.is_empty() {
            return None;
        }
    }
    let joined = common.join("/");
    remap::normalize(if joined.is_empty() { "/" } else { &joined })
}

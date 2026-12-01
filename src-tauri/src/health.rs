//! Library health home page (LIB-15): counts, the last backup's age, snooze/dismiss of items,
//! and the two fixes that live here (back up now, delete empty playlists).

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use cf_core::{ApiError, time::now_ms};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::{
    commands::{blocking, exclusive, exclusive_backed},
    state::AppState,
};

/// Items the page can show. Closed set: it is also the key stored for snooze/dismiss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum HealthItem {
    MissingFiles,
    BackupOverdue,
    Unanalyzed,
    NoCues,
    QuickFixes,
    EmptyPlaylists,
    TooManyGenres,
}

impl HealthItem {
    const ALL: [Self; 7] = [
        Self::MissingFiles,
        Self::BackupOverdue,
        Self::Unanalyzed,
        Self::NoCues,
        Self::QuickFixes,
        Self::EmptyPlaylists,
        Self::TooManyGenres,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::MissingFiles => "missingFiles",
            Self::BackupOverdue => "backupOverdue",
            Self::Unanalyzed => "unanalyzed",
            Self::NoCues => "noCues",
            Self::QuickFixes => "quickFixes",
            Self::EmptyPlaylists => "emptyPlaylists",
            Self::TooManyGenres => "tooManyGenres",
        }
    }
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LibraryHealth {
    pub tracks: u32,
    pub added_week: u32,
    pub missing: u32,
    pub unanalyzed: u32,
    pub no_cues: u32,
    pub empty_playlists: u32,
    pub genres: u32,
    /// Newest library backup (epoch ms), `None` = none yet.
    pub last_backup: Option<f64>,
    /// Items snoozed or dismissed right now.
    pub hidden: Vec<HealthItem>,
}

/// How long "snooze" hides an item.
const SNOOZE_MS: i64 = cf_db::health::WEEK_MS;

#[tauri::command]
#[specta::specta]
pub(crate) async fn health_get(state: State<'_, AppState>) -> Result<LibraryHealth, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    let backups = state.backup_dir.clone();
    blocking(move || {
        let now = now_ms();
        let c = db.health_counts(now)?;
        let stored = db.health_hidden()?;
        let hidden = HealthItem::ALL
            .into_iter()
            .filter(|i| stored.get(i.key()).is_some_and(|until| *until > now))
            .collect();
        #[allow(clippy::cast_precision_loss)] // ms timestamps stay far below 2^53
        let last_backup = crate::state::last_auto_backup(&backups).map(|ms| ms as f64);
        Ok(LibraryHealth {
            tracks: c.tracks,
            added_week: c.added_week,
            missing: c.missing,
            unanalyzed: c.unanalyzed,
            no_cues: c.no_cues,
            empty_playlists: c.empty_playlists,
            genres: c.genres,
            last_backup,
            hidden,
        })
    })
    .await
}

/// Snoozes an item for a week (`dismiss = false`) or hides it until reset (`dismiss = true`).
#[tauri::command]
#[specta::specta]
pub(crate) async fn health_hide(
    state: State<'_, AppState>,
    item: HealthItem,
    dismiss: bool,
) -> Result<(), ApiError> {
    let now = now_ms();
    let until = if dismiss { i64::MAX } else { now + SNOOZE_MS };
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.set_health_hidden(item.key(), Some(until), now)).await
}

/// Shows every snoozed or dismissed item again.
#[tauri::command]
#[specta::specta]
pub(crate) async fn health_reset(state: State<'_, AppState>) -> Result<(), ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    blocking(move || db.clear_health_hidden()).await
}

/// Takes a library backup now (the same snapshot every write job takes first).
#[tauri::command]
#[specta::specta]
pub(crate) async fn health_backup_now(state: State<'_, AppState>) -> Result<(), ApiError> {
    exclusive_backed(&state, "jobs.backupNow", |_| Ok(())).await
}

/// Moves every empty playlist to "Recently deleted" as one undoable action. Returns the count.
#[tauri::command]
#[specta::specta]
pub(crate) async fn health_delete_empty_playlists(
    state: State<'_, AppState>,
) -> Result<u32, ApiError> {
    exclusive(&state, |db| db.delete_empty_playlists(now_ms()))
        .await
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

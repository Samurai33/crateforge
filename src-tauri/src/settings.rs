//! App settings (SYS-05/SYS-11): start screen, date/key formats, mixing mode, shortcut overrides
//! and per-DJ-app library folders. Stored as one JSON value in `setting`. The webview can change
//! everything except `app_paths`: those come from a native folder picker opened from Rust.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::path::PathBuf;

use cf_core::{ApiError, ErrorCode, snapshot::DjApp};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::{
    commands::join_error,
    state::{AppState, save_setting, saved_list},
};

const SETTINGS_KEY: &str = "app_settings";
const MAX_OVERRIDES: usize = 500;
const MAX_KEYS: usize = 4;
const MAX_COMBO: usize = 32;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum StartScreen {
    #[default]
    Home,
    Library,
    LastUsed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum DateFormat {
    #[default]
    System,
    Iso,
    DayMonthYear,
    MonthDayYear,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum KeyNotation {
    #[default]
    Camelot,
    OpenKey,
    Musical,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Mixing {
    #[default]
    Harmonic,
    Fuzzy,
}

/// The user's keys for one command-palette action (empty list = unbound).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ShortcutOverride {
    pub action: String,
    pub keys: Vec<String>,
}

/// Where a DJ app keeps its library (a Wine prefix folder on Linux included).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppPath {
    pub app: DjApp,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct AppSettings {
    pub start_screen: StartScreen,
    pub date_format: DateFormat,
    pub key_notation: KeyNotation,
    pub mixing: Mixing,
    pub shortcuts: Vec<ShortcutOverride>,
    pub app_paths: Vec<AppPath>,
}

/// What the webview may set: everything but `app_paths`.
#[derive(Debug, Clone, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSettingsInput {
    pub start_screen: StartScreen,
    pub date_format: DateFormat,
    pub key_notation: KeyNotation,
    pub mixing: Mixing,
    pub shortcuts: Vec<ShortcutOverride>,
}

fn invalid(msg: &'static str) -> ApiError {
    ApiError::new(ErrorCode::InvalidInput, msg)
}

/// The saved settings; a missing or malformed value falls back to the defaults.
pub(crate) fn load(db: &cf_db::Db) -> AppSettings {
    saved_list::<AppSettings>(db, SETTINGS_KEY)
        .into_iter()
        .next()
        .unwrap_or_default()
}

fn store(db: &cf_db::Db, settings: &AppSettings) -> Result<(), ApiError> {
    save_setting(db, SETTINGS_KEY, &[settings]).map_err(|e| ApiError::internal(e.to_string()))
}

/// Action ids are `[a-z0-9-]{1,64}`.
fn valid_action(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

const NAMED_KEYS: &[&str] = &[
    "space",
    "enter",
    "escape",
    "tab",
    "backspace",
    "delete",
    "home",
    "end",
    "pageup",
    "pagedown",
    "arrowleft",
    "arrowright",
    "arrowup",
    "arrowdown",
];
const PUNCT_KEYS: &[u8] = b",./;'[]-=`\\";

/// The grammar of `src/lib/shortcuts.ts`: `+`-joined lowercase parts, modifiers `mod`/`alt`/
/// `shift` (each at most once), then one key: a letter, digit, punctuation, `f1`..`f24` or a
/// named key.
fn valid_combo(combo: &str) -> bool {
    if combo.is_empty() || combo.len() > MAX_COMBO {
        return false;
    }
    let parts: Vec<&str> = combo.split('+').collect();
    let Some((key, mods)) = parts.split_last() else {
        return false;
    };
    let mut seen = [false; 3];
    for m in mods {
        let i = match *m {
            "mod" => 0,
            "alt" => 1,
            "shift" => 2,
            _ => return false,
        };
        if std::mem::replace(&mut seen[i], true) {
            return false;
        }
    }
    let single = key.len() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || PUNCT_KEYS.contains(&b));
    let function = key.strip_prefix('f').is_some_and(|n| {
        !n.starts_with('0')
            && n.bytes().all(|b| b.is_ascii_digit())
            && n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n))
    });
    single || function || NAMED_KEYS.contains(key)
}

fn validate(input: &AppSettingsInput) -> Result<(), ApiError> {
    if input.shortcuts.len() > MAX_OVERRIDES {
        return Err(invalid("too many shortcut overrides"));
    }
    let mut seen = std::collections::HashSet::new();
    for s in &input.shortcuts {
        if !valid_action(&s.action) || !seen.insert(s.action.as_str()) {
            return Err(invalid("invalid action id"));
        }
        if s.keys.len() > MAX_KEYS || !s.keys.iter().all(|k| valid_combo(k)) {
            return Err(invalid("invalid shortcut"));
        }
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn settings_get(state: State<'_, AppState>) -> Result<AppSettings, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || load(&db))
        .await
        .map_err(crate::commands::join_error)
}

/// Saves everything except the DJ-app folders, which are kept as they are.
#[tauri::command]
#[specta::specta]
pub(crate) async fn settings_set(
    state: State<'_, AppState>,
    settings: AppSettingsInput,
) -> Result<AppSettings, ApiError> {
    validate(&settings)?;
    let db = std::sync::Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let mut saved = load(&db);
        saved.start_screen = settings.start_screen;
        saved.date_format = settings.date_format;
        saved.key_notation = settings.key_notation;
        saved.mixing = settings.mixing;
        saved.shortcuts = settings.shortcuts;
        store(&db, &saved)?;
        Ok(saved)
    })
    .await
    .map_err(crate::commands::join_error)?
}

/// UNC paths (`\\host\share`, `//host/share`): opening one can send NTLM credentials.
pub(crate) fn is_unc(path: &str) -> bool {
    path.starts_with("\\\\") || path.starts_with("//")
}

/// Lets the user choose the folder where `app` keeps its library; `None` = cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn settings_pick_app_path(
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    app: DjApp,
) -> Result<Option<AppSettings>, ApiError> {
    let Some(folder) = crate::commands::pick_folder(app_handle).await? else {
        return Ok(None);
    };
    let path = folder
        .to_str()
        .map(|p| cf_scan::walk::strip_verbatim(p).into_owned())
        .filter(|p| !p.is_empty() && !is_unc(p) && std::path::Path::new(p).is_absolute())
        .ok_or_else(|| invalid("this folder can't be used"))?;
    let mut saved = load(&state.db);
    saved.app_paths.retain(|p| p.app != app);
    saved.app_paths.push(AppPath { app, path });
    store(&state.db, &saved)?;
    Ok(Some(saved))
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn settings_clear_app_path(
    state: State<'_, AppState>,
    app: DjApp,
) -> Result<AppSettings, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let mut saved = load(&db);
        saved.app_paths.retain(|p| p.app != app);
        store(&db, &saved)?;
        Ok(saved)
    })
    .await
    .map_err(crate::commands::join_error)?
}

/// Where a file dialog for `app` should start: the saved folder if it still exists. Never a UNC
/// path.
fn start_dir(db: &cf_db::Db, app: Option<DjApp>) -> Option<PathBuf> {
    let app = app?;
    let path = load(db).app_paths.into_iter().find(|p| p.app == app)?.path;
    let dir = PathBuf::from(path);
    (!is_unc(&dir.to_string_lossy()) && dir.is_dir()).then_some(dir)
}

/// [`start_dir`] off the async thread (it touches the disk).
pub(crate) async fn start_dir_blocking(
    state: &AppState,
    app: Option<DjApp>,
) -> Result<Option<PathBuf>, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || start_dir(&db, app))
        .await
        .map_err(join_error)
}

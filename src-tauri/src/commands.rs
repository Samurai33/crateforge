//! IPC commands. Keep them thin: validate → call a crate → map the error to `cf_core::ApiError`
//! (CLAUDE.md). Infallible commands return their value directly.

use serde::Serialize;
use specta::Type;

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

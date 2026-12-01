//! Typed events pushed from Rust to the UI (ARCHITECTURE.md §3).

use cf_audio::player::PlayerStatus;
use cf_jobs::JobInfo;
use serde::Serialize;
use specta::Type;
use tauri_specta::Event;

/// A job was queued, made progress or finished (`job://` in the architecture doc).
#[derive(Debug, Clone, Serialize, Type, Event)]
pub(crate) struct JobUpdated(pub(crate) JobInfo);

/// Player state changed, or a 30 Hz position update while playing (LIB-05).
#[derive(Debug, Clone, Serialize, Type, Event)]
pub(crate) struct PlayerChanged(pub(crate) PlayerStatus);

/// A Relocate scan finished with `count` matches; fetch them with `libraryRelocatePlan`.
#[derive(Debug, Clone, Serialize, Type, Event)]
pub(crate) struct RelocatePlanReady {
    pub(crate) count: u32,
}

/// A track's overview waveform was computed and cached; fetch it with `waveformOverview`.
#[derive(Debug, Clone, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WaveformReady {
    pub(crate) track_id: f64,
}

/// The user clicked a native menu item; `id` is the command-palette action to run (SYS-09).
#[derive(Debug, Clone, Serialize, Type, Event)]
pub(crate) struct MenuAction {
    pub(crate) id: String,
}

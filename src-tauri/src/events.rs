//! Typed events pushed from Rust to the UI (ARCHITECTURE.md §3).

use cf_jobs::JobInfo;
use serde::Serialize;
use specta::Type;
use tauri_specta::Event;

/// A job was queued, made progress or finished (`job://` in the architecture doc).
#[derive(Debug, Clone, Serialize, Type, Event)]
pub(crate) struct JobUpdated(pub(crate) JobInfo);

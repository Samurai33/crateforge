//! A DJ library as a whole, in normalized form (docs/features/sync.md §1): what an adapter reads
//! from a DJ app (Rekordbox XML, Traktor NML, Apple Music XML…) and what an export writes back.
//! No IO here. Times are milliseconds (`f64`), dates UTC epoch ms, BPM `f64`.

use serde::{Deserialize, Serialize};

/// The DJ apps (and file formats) we read or write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum DjApp {
    Rekordbox,
    Traktor,
    AppleMusic,
    Serato,
    Engine,
    VirtualDj,
    Mixxx,
}

impl DjApp {
    /// Stable key stored in `app_link.app`.
    pub fn key(self) -> &'static str {
        match self {
            Self::Rekordbox => "rekordbox",
            Self::Traktor => "traktor",
            Self::AppleMusic => "apple_music",
            Self::Serato => "serato",
            Self::Engine => "engine",
            Self::VirtualDj => "virtualdj",
            Self::Mixxx => "mixxx",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CueKind {
    /// Hot cue in `slot` (0-based).
    Hot,
    /// Memory cue (Rekordbox) / non-hot cue (Traktor `HOTCUE=-1`).
    Memory,
    Loop,
    FadeIn,
    FadeOut,
    Load,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapCue {
    pub kind: CueKind,
    /// Hot cue slot, 0-based; `None` for memory cues. A loop may also sit on a hot slot.
    pub slot: Option<u8>,
    pub start_ms: f64,
    /// Loops only.
    pub end_ms: Option<f64>,
    pub label: Option<String>,
    /// `0xRRGGBB`.
    pub color: Option<u32>,
}

/// One beatgrid segment (multi-segment grids are a list, SYNC-19).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridMarker {
    pub pos_ms: f64,
    pub bpm: f64,
    /// 1..=4: which beat of the bar `pos_ms` is.
    pub beat_in_bar: u8,
}

/// A track as the app stores it. Every field optional except identity; unknown app-specific data
/// the writer must keep goes in `extra` (opaque to us).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SnapTrack {
    /// The app's own id (Rekordbox `TrackID`, Traktor location key, Apple `Track ID`).
    pub external_id: String,
    /// On our side of an export: the target app's id for this track from a previous sync
    /// (`app_link`), so a relocated file stays the same track in the app (SAFE-12). Adapters
    /// leave it `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_id: Option<String>,
    /// Absolute local path, forward slashes, as decoded from the app's format. `None` for
    /// streaming references (LIB-26), which keep `stream_uri` instead.
    pub path: Option<String>,
    pub stream_uri: Option<String>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub remixer: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub label: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub grouping: Option<String>,
    pub comment: Option<String>,
    pub mix: Option<String>,
    /// LIB-17 Producer (Traktor `INFO PRODUCER`). Only adapters whose format has a native field
    /// fill it (E25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    /// Second comment (LIB-17 Comment 2). Traktor keeps it in `INFO RATING` (E25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment2: Option<String>,
    pub year: Option<i32>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub bpm: Option<f64>,
    /// Any notation the app uses; normalized later with `cf_core::key::parse_key`.
    pub key: Option<String>,
    /// 0..=5 stars.
    pub rating: Option<u8>,
    /// `0xRRGGBB`.
    pub color: Option<u32>,
    pub play_count: Option<i64>,
    pub date_added_ms: Option<i64>,
    pub duration_ms: Option<f64>,
    pub bitrate: Option<i32>,
    pub sample_rate: Option<i32>,
    pub file_size: Option<i64>,
    pub kind: Option<String>,
    /// On our side: the MP3 encoder tag (`LAME3.100`, `Lavf`, …) our scanner found, used for the
    /// per-app cue offset (SYNC-17, [`crate::offsets`]). Adapters leave it `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoder: Option<String>,
    pub cues: Vec<SnapCue>,
    pub grid: Vec<GridMarker>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SnapNode {
    Folder {
        name: String,
        children: Vec<SnapNode>,
    },
    /// Entries are `SnapTrack::external_id`s in playlist order (repeats allowed, PL-13).
    Playlist { name: String, entries: Vec<String> },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub app: Option<DjApp>,
    /// App/format version as found (e.g. Rekordbox `PRODUCT Version`, NML `VERSION`), for SAFE-06.
    pub version: Option<String>,
    pub tracks: Vec<SnapTrack>,
    /// Top-level playlists and folders (the app's root folder itself is not included).
    pub playlists: Vec<SnapNode>,
}

/// Hard limits for every parser (SECURITY.md §3).
pub mod limits {
    /// Largest XML / NML / plist file we read.
    pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
    /// Deepest element nesting (folders inside folders included).
    pub const MAX_DEPTH: usize = 64;
    pub const MAX_TRACKS: usize = 2_000_000;
    pub const MAX_CUES_PER_TRACK: usize = 256;
    pub const MAX_GRID_MARKERS: usize = 10_000;
    pub const MAX_PLAYLIST_ENTRIES: usize = 2_000_000;
    /// Playlists + folders in one file (the library caps lists at the same number).
    pub const MAX_LISTS: usize = 10_000;
    pub const MAX_TEXT: usize = 8 * 1024;
    /// Largest decoded in-file analysis tag we look at (Serato Markers2 is a few KiB).
    pub const MAX_BLOB: usize = 1024 * 1024;
}

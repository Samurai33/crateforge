//! Import from and export to DJ apps (SYNC-01/03/07/21, SAFE-01/02/04/06/07/09, DD-09).
//!
//! Files are chosen with the native dialog opened from Rust, so a path never comes from the
//! webview. Reading a DJ library is a read job; importing is a write job (library backed up
//! first); exporting backs up the target file, writes to a temporary file next to it and
//! renames it into place, reads it back to verify and restores the backup on a mismatch.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::io::{BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use cf_core::{
    ApiError, ErrorCode,
    snapshot::{DjApp, Snapshot, limits},
    time::now_ms,
};
use cf_db::snapshot::{ImportOptions, ImportReport};
use cf_formats::sync::{Blocker, PlanSummary, Support, SyncOptions, VerifyReport};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::{
    commands::{exclusive, ids_from, join_error},
    state::{AppState, save_setting, saved_list},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SourceKind {
    Library,
    M3u,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenedSource {
    /// `None` for an M3U playlist.
    pub app: Option<DjApp>,
    pub file_name: String,
    pub folder: String,
    pub modified: Option<f64>,
    pub size: f64,
    pub version: Option<String>,
    pub support: Support,
    pub tracks: u32,
    pub playlists: u32,
    pub streaming: u32,
    /// Serato only: what was read from the audio files themselves (cues, grids).
    pub analysis: Option<AnalysisRead>,
}

/// Serato keeps cues and grids inside the audio files (docs/formats/serato.md §5); reading them
/// opens each file, so only files in approved folders are read (`fs_guard`).
#[derive(Debug, Clone, Copy, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnalysisRead {
    /// Tracks with at least one cue or loop read.
    pub cues: u32,
    /// Tracks with a beatgrid read.
    pub grids: u32,
    /// Tracks whose file is in a folder CrateForge may not open yet: nothing read.
    pub not_allowed: u32,
}

/// Reads Serato's in-file cues, loops and grids into `snap` for files the policy allows.
fn attach_serato_analysis(
    snap: &mut Snapshot,
    policy: &cf_scan::PathPolicy,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> AnalysisRead {
    use cf_formats::serato as s;
    let mut read = AnalysisRead::default();
    let mut idx = Vec::new();
    let mut paths = Vec::new();
    for (i, t) in snap.tracks.iter().enumerate() {
        let Some(p) = t.path.as_deref() else {
            continue;
        };
        match policy.check(p) {
            Ok(g) => {
                idx.push(i);
                paths.push(g.as_path().to_path_buf());
            }
            Err(_) => read.not_allowed += 1,
        }
    }
    let payload = |b: &cf_tags::serato::Blob, name: &str| match b {
        cf_tags::serato::Blob::Geob(bytes) => Some(bytes.clone()),
        cf_tags::serato::Blob::Base64(text) => s::unwrap_base64(text, name),
    };
    for (i, blobs) in idx
        .into_iter()
        .zip(cf_tags::serato::read_serato_many(&paths, cancelled))
    {
        let Some(blobs) = blobs else { continue };
        let t = &mut snap.tracks[i];
        if let Some(m) = blobs
            .markers2
            .as_ref()
            .and_then(|b| payload(b, "Serato Markers2"))
            .and_then(|p| s::decode_markers2(&p))
            && !m.cues.is_empty()
        {
            t.cues = m.cues;
            read.cues += 1;
        }
        // Serato 5's tempo map is newer than the legacy grid when both exist.
        let grid = blobs
            .tempo_map
            .as_ref()
            .and_then(|b| payload(b, "Serato Tempo Map"))
            .and_then(|p| s::decode_tempo_map(&p))
            .or_else(|| {
                blobs
                    .beatgrid
                    .as_ref()
                    .and_then(|b| payload(b, "Serato BeatGrid"))
                    .and_then(|p| s::decode_beatgrid(&p))
            });
        if let Some(g) = grid {
            t.grid = g;
            read.grids += 1;
        }
    }
    read
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TargetInfo {
    pub app: DjApp,
    pub file_name: String,
    pub folder: String,
    pub modified: Option<f64>,
    pub version: Option<String>,
    pub support: Support,
    pub running: bool,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportPreview {
    pub plan: PlanSummary,
    pub blockers: Vec<Blocker>,
    pub target: TargetInfo,
}

#[derive(Debug, Clone, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportReport {
    pub verify: VerifyReport,
    pub rolled_back: bool,
    /// File name of the target backup (in the app's backup folder), empty when there was none.
    pub backup_file: String,
    /// DD-09: archived tracks the app still lists ("Artist - Title").
    pub remove_in_rekordbox: Vec<String>,
    /// Serato: the files are written; Serato imports them the next time it opens (§10.3).
    pub open_app_to_finish: bool,
    /// Serato: our tracks on another drive than the chosen `_Serato_` (not exported there).
    pub other_drive: u32,
}

#[derive(Debug, Default)]
pub(crate) struct SyncState {
    source: Option<(OpenedSource, Arc<Snapshot>)>,
    targets: Vec<(DjApp, PathBuf)>,
    report: Option<ExportReport>,
}

pub(crate) type SyncCell = Arc<Mutex<SyncState>>;

fn lock(cell: &SyncCell) -> std::sync::MutexGuard<'_, SyncState> {
    cell.lock().unwrap_or_else(PoisonError::into_inner)
}

fn options_key(app: DjApp) -> String {
    format!("sync_options.{}", app.key())
}

fn app_name(app: DjApp) -> &'static str {
    match app {
        DjApp::Rekordbox => "rekordbox",
        DjApp::Traktor => "Traktor",
        DjApp::AppleMusic => "Music",
        DjApp::Serato => "Serato DJ",
        DjApp::Engine => "Engine DJ",
        DjApp::VirtualDj => "virtualdj",
        DjApp::Mixxx => "mixxx",
    }
}

/// Exact process names per app (docs/formats/dj-formats.md), lowercase. Exact, not prefixes:
/// "music" would match unrelated tools such as `MusicBrainz` Picard.
fn process_names(app: DjApp) -> &'static [&'static str] {
    match app {
        DjApp::Rekordbox => &[
            "rekordbox",
            "rekordbox.exe",
            "rekordboxagent",
            "rekordboxagent.exe",
        ],
        DjApp::Traktor => &[
            "traktor",
            "traktor.exe",
            "traktor pro 4",
            "traktor pro 4.exe",
        ],
        DjApp::AppleMusic if cfg!(target_os = "macos") => &["music", "itunes"],
        DjApp::AppleMusic => &["itunes.exe", "itunes"],
        DjApp::Serato => &[
            "serato dj pro",
            "serato dj pro.exe",
            "serato dj lite",
            "serato dj lite.exe",
        ],
        DjApp::Engine => &["engine dj", "engine dj.exe"],
        DjApp::VirtualDj => &["virtualdj", "virtualdj.exe"],
        DjApp::Mixxx => &["mixxx", "mixxx.exe"],
    }
}

/// SAFE-05 minimum: is the app running right now (`sysinfo` process names)?
fn is_running(app: DjApp) -> bool {
    // A system we can't inspect counts as "not running": the user still sees the target's state.
    let Ok(mut sys) = sysinfo::System::new() else {
        return false;
    };
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let names = process_names(app);
    sys.processes().values().any(|p| {
        let n = p.name().to_string_lossy().to_lowercase();
        names.contains(&n.as_str())
    })
}

fn invalid(msg: &'static str) -> ApiError {
    ApiError::new(ErrorCode::InvalidInput, msg)
}

/// A file the user picked: must be a regular file (no symlink, FIFO or device) under the cap.
fn check_source(path: &Path) -> Result<std::fs::Metadata, ApiError> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| ApiError::new(ErrorCode::NotFound, "The file can't be read."))?;
    if !meta.file_type().is_file() {
        return Err(invalid("not a regular file"));
    }
    if meta.len() > limits::MAX_FILE_BYTES {
        return Err(invalid("file too large"));
    }
    Ok(meta)
}

#[allow(clippy::cast_precision_loss)] // ms timestamps stay far below 2^53
fn modified_ms(meta: &std::fs::Metadata) -> Option<f64> {
    let t = meta
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(t.as_millis() as f64)
}

fn names(path: &Path) -> (String, String) {
    let file = path
        .file_name()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = path
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    (file, folder)
}

/// Opens `path` for reading at job time: still a regular file (not swapped for a symlink or
/// device since the dialog) and under the size cap.
fn open_checked(path: &Path) -> std::io::Result<std::fs::File> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.file_type().is_file() || meta.len() > limits::MAX_FILE_BYTES {
        return Err(std::io::Error::other("not a regular file or too large"));
    }
    std::fs::File::open(path)
}

/// The whole file, never more than `MAX_FILE_BYTES` (a file that grows after the check fails).
fn read_capped(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    open_checked(path)?
        .take(limits::MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > limits::MAX_FILE_BYTES) {
        return Err(std::io::Error::other("file too large"));
    }
    Ok(bytes)
}

/// Serato's location database for a `_Serato_` folder (docs/formats/serato.md §10.2): a drive
/// store keeps `_Serato_/Library/location.sqlite`; the boot drive's lives in the local app data
/// folder (`%LOCALAPPDATA%/Serato/Library/root.sqlite`, `~/Library/Application Support/...`).
fn serato_store(dir: &Path) -> Option<PathBuf> {
    // A real `Library` folder only: a symlink/junction would read a database from elsewhere.
    let library = dir.join("Library");
    let drive = library.join("location.sqlite");
    if std::fs::symlink_metadata(&library).is_ok_and(|m| m.file_type().is_dir())
        && std::fs::symlink_metadata(&drive).is_ok()
    {
        return Some(drive);
    }
    let text = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let home = dirs::home_dir()?;
    let boot = cf_formats::serato::drive_root(&text(&home));
    if cf_formats::serato::drive_root(&text(dir)) != boot {
        return None;
    }
    dirs::data_local_dir().map(|d| d.join("Serato").join("Library").join("root.sqlite"))
}

/// A `_Serato_` folder, read whole: the legacy files, the library database (version guard) and
/// the snapshot. The version is the SQLite schema, `dbv2` without one (SAFE-06).
#[derive(Debug)]
pub(crate) struct SeratoRead {
    pub files: cf_formats::serato::Files,
    pub db: Option<cf_formats::serato::LibraryDb>,
    pub snap: Snapshot,
    pub root: String,
}

fn read_serato(dir: &Path) -> Result<SeratoRead, cf_formats::FormatError> {
    let files = cf_formats::serato::load(dir)?;
    let root = cf_formats::serato::drive_root(&dir.to_string_lossy());
    let db = match serato_store(dir) {
        Some(p) => cf_formats::serato::read_library_db(&p, &std::env::temp_dir())?,
        None => None,
    };
    let mut snap = cf_formats::serato::read(&files, &root)?;
    snap.version = Some(cf_formats::serato::version_text(db.as_ref()));
    Ok(SeratoRead {
        files,
        db,
        snap,
        root,
    })
}

/// A folder the user picked for Serato: a real directory (no symlink) holding `database V2`.
fn check_serato_dir(path: &Path) -> Result<std::fs::Metadata, ApiError> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| ApiError::new(ErrorCode::NotFound, "The folder can't be read."))?;
    if !meta.file_type().is_dir() {
        return Err(invalid("not a folder"));
    }
    check_source(&path.join(cf_formats::serato::DB_FILE))
        .map_err(|_| invalid("not a Serato library folder"))
}

fn parse(
    app: Option<DjApp>,
    kind: SourceKind,
    path: &Path,
) -> Result<Snapshot, cf_formats::FormatError> {
    if app == Some(DjApp::Serato) && kind == SourceKind::Library {
        return read_serato(path).map(|r| r.snap);
    }
    let file = open_checked(path)?;
    // The parsers also cap what they read; this bounds the reader itself.
    let capped = || BufReader::new((&file).take(limits::MAX_FILE_BYTES + 1));
    if kind == SourceKind::M3u {
        let base = path
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"));
        return cf_formats::m3u::read(capped(), base.as_deref());
    }
    match app {
        Some(DjApp::Rekordbox) => cf_formats::rekordbox::read(capped()),
        Some(DjApp::Traktor) => cf_formats::traktor::read(capped()),
        // The plist reader needs `Seek` and checks the length and the cap itself.
        Some(DjApp::AppleMusic) => cf_formats::apple::read(BufReader::new(&file)),
        _ => Err(cf_formats::FormatError::Invalid("supported")),
    }
}

fn count_playlists(nodes: &[cf_core::snapshot::SnapNode]) -> u32 {
    nodes
        .iter()
        .map(|n| match n {
            cf_core::snapshot::SnapNode::Folder { children, .. } => count_playlists(children),
            cf_core::snapshot::SnapNode::Playlist { .. } => 1,
        })
        .sum()
}

/// Shows the native file picker for `app`'s library (or an M3U) and starts reading it in a job.
/// `None` = cancelled; otherwise the job id (label `jobs.syncRead`), then see [`sync_source`].
#[tauri::command]
#[specta::specta]
pub(crate) async fn sync_open(
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    app: Option<DjApp>,
    kind: SourceKind,
) -> Result<Option<u32>, ApiError> {
    use tauri_plugin_dialog::DialogExt as _;
    let (label, exts): (&str, &[&str]) = match (kind, app) {
        (SourceKind::M3u, _) => ("M3U", &["m3u", "m3u8"]),
        (_, Some(DjApp::Traktor)) => ("Traktor collection", &["nml"]),
        (_, Some(DjApp::Rekordbox | DjApp::AppleMusic)) => ("XML", &["xml"]),
        (_, Some(DjApp::Serato)) => ("_Serato_", &[]),
        _ => return Err(invalid("this app can't be imported yet")),
    };
    let serato = kind == SourceKind::Library && app == Some(DjApp::Serato);
    let dialog = app_handle.clone();
    let start = crate::settings::start_dir_blocking(&state, app).await?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut d = dialog.dialog().file();
        if let Some(dir) = start {
            d = d.set_directory(dir);
        }
        if serato {
            // Serato's library is the `_Serato_` folder, not one file.
            return d.blocking_pick_folder();
        }
        d.add_filter(label, exts).blocking_pick_file()
    })
    .await
    .map_err(join_error)?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    let meta = if serato {
        check_serato_dir(&path)?
    } else {
        check_source(&path)?
    };
    let cell = Arc::clone(&state.sync);
    let policy = serato.then(|| {
        state
            .roots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    });
    let id = state
        .jobs
        .spawn(
            cf_jobs::JobKind::Sync,
            cf_jobs::JobMode::Read,
            "jobs.syncRead",
            move |ctx| {
                let mut snap = parse(app, kind, &path)
                    .map_err(|e| cf_jobs::JobError::failed("errors.sync_read_failed", e))?;
                ctx.checkpoint()?;
                let analysis = policy
                    .as_ref()
                    .map(|p| attach_serato_analysis(&mut snap, p, &|| ctx.checkpoint().is_err()));
                ctx.checkpoint()?;
                let (file_name, folder) = names(&path);
                #[allow(clippy::cast_precision_loss)]
                let info = OpenedSource {
                    app,
                    file_name,
                    folder,
                    modified: modified_ms(&meta),
                    size: meta.len() as f64,
                    support: app.map_or(Support::Supported, |a| {
                        cf_formats::sync::version_support(a, snap.version.as_deref())
                    }),
                    version: snap.version.clone(),
                    tracks: u32::try_from(snap.tracks.len()).unwrap_or(u32::MAX),
                    playlists: count_playlists(&snap.playlists),
                    streaming: u32::try_from(
                        snap.tracks.iter().filter(|t| t.path.is_none()).count(),
                    )
                    .unwrap_or(u32::MAX),
                    analysis,
                };
                lock(&cell).source = Some((info, Arc::new(snap)));
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))?;
    Ok(Some(id))
}

/// The source read by the last [`sync_open`] job.
#[tauri::command]
#[specta::specta]
pub(crate) fn sync_source(state: State<'_, AppState>) -> Option<OpenedSource> {
    lock(&state.sync).source.as_ref().map(|(i, _)| i.clone())
}

fn source(state: &AppState) -> Result<(OpenedSource, Arc<Snapshot>), ApiError> {
    lock(&state.sync)
        .source
        .clone()
        .ok_or_else(|| invalid("open a library first"))
}

fn check_import_options(opts: &ImportOptions) -> Result<(), ApiError> {
    let n = opts.folder_name.trim().chars().count();
    if n == 0 || n > 128 {
        return Err(invalid("folder name length out of range"));
    }
    Ok(())
}

/// What importing the opened source would do (a rolled-back dry run).
#[tauri::command]
#[specta::specta]
pub(crate) async fn sync_import_preview(
    state: State<'_, AppState>,
    options: ImportOptions,
) -> Result<ImportReport, ApiError> {
    check_import_options(&options)?;
    let (_, snap) = source(&state)?;
    exclusive(&state, move |db| {
        db.preview_snapshot_import(&snap, &options, now_ms())
    })
    .await
}

/// Imports the opened source into the library (write job, library backed up first; not undoable).
#[tauri::command]
#[specta::specta]
pub(crate) fn sync_import(
    state: State<'_, AppState>,
    options: ImportOptions,
) -> Result<u32, ApiError> {
    check_import_options(&options)?;
    let (info, snap) = source(&state)?;
    if info.support == Support::Unknown {
        // SAFE-06: an unknown version is read-only — shown, never merged blindly.
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "unknown library version",
        ));
    }
    let db = Arc::clone(&state.db);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::Sync,
            cf_jobs::JobMode::Write,
            "jobs.syncImport",
            move |ctx| {
                let report = db
                    .import_snapshot(&snap, &options, now_ms(), &|| ctx.checkpoint().is_err())
                    .map_err(|e| match e {
                        cf_db::DbError::Cancelled => cf_jobs::JobError::Cancelled,
                        other => cf_jobs::JobError::failed("errors.sync_import_failed", other),
                    })?;
                tracing::info!(
                    added = report.added,
                    matched = report.matched,
                    "library imported"
                );
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

#[tauri::command]
#[specta::specta]
pub(crate) fn sync_options_get(state: State<'_, AppState>, app: DjApp) -> SyncOptions {
    // A malformed saved value falls back to the defaults.
    let saved: Vec<SyncOptions> = saved_list(&state.db, &options_key(app));
    saved.into_iter().next().unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub(crate) fn sync_options_set(
    state: State<'_, AppState>,
    app: DjApp,
    options: SyncOptions,
) -> Result<(), ApiError> {
    if options.exclude_prefix.chars().count() > 64 {
        return Err(invalid("prefix too long"));
    }
    save_setting(&state.db, &options_key(app), &[options])
        .map_err(|e| ApiError::internal(e.to_string()))
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn sync_is_running(app: DjApp) -> Result<bool, ApiError> {
    tauri::async_runtime::spawn_blocking(move || is_running(app))
        .await
        .map_err(join_error)
}

/// The export targets chosen this session with their resolved version (SYS-10 diagnostic bundle;
/// the bundle redacts the folders).
pub(crate) fn sync_targets(state: &AppState) -> Vec<TargetInfo> {
    let targets = lock(&state.sync).targets.clone();
    targets
        .iter()
        .filter_map(|(app, path)| target_info(*app, path).ok())
        .collect()
}

/// A target the user picked: absent (a new Rekordbox XML), a regular file, or (Serato) the
/// `_Serato_` folder — never a symlink.
fn target_info(app: DjApp, path: &Path) -> Result<TargetInfo, ApiError> {
    if app == DjApp::Serato {
        return serato_target_info(path);
    }
    let (file_name, folder) = names(path);
    let meta = std::fs::symlink_metadata(path).ok();
    let exists = meta.is_some();
    if let Some(m) = &meta
        && (!m.file_type().is_file() || m.len() > limits::MAX_FILE_BYTES)
    {
        return Err(invalid("not a regular file"));
    }
    let version = if exists && app == DjApp::Traktor {
        parse(Some(app), SourceKind::Library, path)
            .ok()
            .and_then(|s| s.version)
    } else {
        None
    };
    Ok(TargetInfo {
        app,
        file_name,
        folder,
        modified: meta.as_ref().and_then(modified_ms),
        support: if exists {
            cf_formats::sync::version_support(app, version.as_deref())
        } else {
            Support::Supported
        },
        version,
        running: is_running(app),
        exists,
    })
}

/// Serato's target is the `_Serato_` folder; its version is the location's SQLite schema.
fn serato_target_info(path: &Path) -> Result<TargetInfo, ApiError> {
    let meta = check_serato_dir(path)?;
    let (file_name, folder) = names(path);
    let version = read_serato(path).ok().and_then(|r| r.snap.version);
    Ok(TargetInfo {
        app: DjApp::Serato,
        file_name,
        folder,
        modified: modified_ms(&meta),
        support: cf_formats::sync::version_support(DjApp::Serato, version.as_deref()),
        version,
        running: is_running(DjApp::Serato),
        exists: true,
    })
}

/// Picks where to export: Traktor = the existing collection.nml; Rekordbox = a new or existing XML.
#[tauri::command]
#[specta::specta]
pub(crate) async fn sync_choose_target(
    app_handle: tauri::AppHandle,
    state: State<'_, AppState>,
    app: DjApp,
) -> Result<Option<TargetInfo>, ApiError> {
    use tauri_plugin_dialog::DialogExt as _;
    let dialog = app_handle.clone();
    let start = crate::settings::start_dir_blocking(&state, Some(app)).await?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let with_start = |d: tauri_plugin_dialog::FileDialogBuilder<tauri::Wry>| match start {
            Some(dir) => d.set_directory(dir),
            None => d,
        };
        match app {
            DjApp::Traktor => with_start(
                dialog
                    .dialog()
                    .file()
                    .add_filter("Traktor collection", &["nml"]),
            )
            .blocking_pick_file(),
            DjApp::Rekordbox => with_start(
                dialog
                    .dialog()
                    .file()
                    .add_filter("XML", &["xml"])
                    .set_file_name("crateforge-rekordbox.xml"),
            )
            .blocking_save_file(),
            DjApp::Serato => with_start(dialog.dialog().file()).blocking_pick_folder(),
            _ => None,
        }
    })
    .await
    .map_err(join_error)?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    let info = tauri::async_runtime::spawn_blocking({
        let path = path.clone();
        move || target_info(app, &path)
    })
    .await
    .map_err(join_error)??;
    let mut sync = lock(&state.sync);
    sync.targets.retain(|(a, _)| *a != app);
    sync.targets.push((app, path));
    Ok(Some(info))
}

fn target_path(state: &AppState, app: DjApp) -> Result<PathBuf, ApiError> {
    lock(&state.sync)
        .targets
        .iter()
        .find(|(a, _)| *a == app)
        .map(|(_, p)| p.clone())
        .ok_or_else(|| invalid("choose where to export first"))
}

/// Our snapshot for `app` before conversion: custom tags folded into comment/grouping (TAG-04).
fn ours(
    db: &cf_db::Db,
    app: DjApp,
    lists: Option<&[i64]>,
    opts: &SyncOptions,
) -> cf_db::Result<Snapshot> {
    let mut snap = db.library_snapshot(lists, Some(app))?;
    if opts.tags_to != cf_formats::sync::TagTarget::None {
        let tags = db.tag_pairs()?;
        for t in &mut snap.tracks {
            let Some(pairs) = t
                .external_id
                .parse::<i64>()
                .ok()
                .and_then(|id| tags.get(&id))
            else {
                continue;
            };
            let text = cf_formats::sync::tags_text(pairs);
            let field = if opts.tags_to == cf_formats::sync::TagTarget::Comment {
                &mut t.comment
            } else {
                &mut t.grouping
            };
            *field = Some(match field.take() {
                Some(cur) if !cur.trim().is_empty() => format!("{cur} {text}"),
                _ => text,
            });
        }
    }
    Ok(snap)
}

fn theirs(app: DjApp, path: &Path) -> Option<Snapshot> {
    // `parse` re-checks "regular file under the cap" when it opens the file.
    parse(Some(app), SourceKind::Library, path).ok()
}

#[tauri::command]
#[specta::specta]
pub(crate) async fn sync_export_preview(
    state: State<'_, AppState>,
    app: DjApp,
    lists: Option<Vec<f64>>,
) -> Result<ExportPreview, ApiError> {
    let path = target_path(&state, app)?;
    let lists = lists.map(ids_from).transpose()?;
    let opts = sync_options_get(state.clone(), app);
    let db = Arc::clone(&state.db);
    tauri::async_runtime::spawn_blocking(move || {
        let ours = ours(&db, app, lists.as_deref(), &opts).map_err(crate::commands::db_error)?;
        let theirs = theirs(app, &path);
        let (converted, mut plan) = cf_formats::sync::convert(&ours, theirs.as_ref(), app, &opts);
        if app == DjApp::Serato {
            serato_counts(&converted, &path, &mut plan);
        }
        Ok(ExportPreview {
            plan,
            blockers: cf_formats::sync::sanity(&converted),
            target: target_info(app, &path)?,
        })
    })
    .await
    .map_err(join_error)?
}

/// Replaces `path` atomically: `emit` writes a uniquely named temp file in the same folder
/// (`create_new`, so nothing existing is touched), which is synced and renamed into place.
/// The temp file is removed on any error.
fn replace_file(
    path: &Path,
    emit: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let (name, _) = names(path);
    let tmp = path.with_file_name(format!(
        ".{name}.cf-{}-{}.tmp",
        now_ms(),
        std::process::id()
    ));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let mut w = std::io::BufWriter::new(file);
    let done = emit(&mut w)
        .and_then(|()| w.flush())
        .and_then(|()| w.get_ref().sync_all())
        .and_then(|()| {
            drop(w);
            std::fs::rename(&tmp, path)
        });
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// Writes `snap` for `app` over `path` (temp file + rename).
fn write_target(
    app: DjApp,
    snap: &Snapshot,
    original: Option<&[u8]>,
    mirror: bool,
    path: &Path,
) -> std::io::Result<()> {
    replace_file(path, |w| {
        match app {
            DjApp::Rekordbox => cf_formats::rekordbox::write(snap, w),
            DjApp::Traktor => cf_formats::traktor::write(snap, original, mirror, w),
            _ => Err(cf_formats::FormatError::Invalid("supported")),
        }
        .map_err(std::io::Error::other)
    })
}

/// Serato's preview counts come from the files the export would really write: the generic diff
/// counts every field Serato doesn't store as an update. Merge only: nothing is removed.
fn serato_counts(converted: &Snapshot, dir: &Path, plan: &mut PlanSummary) {
    let Some(p) = read_serato(dir)
        .ok()
        .and_then(|r| cf_formats::serato::write(converted, &r.files, &r.root).ok())
    else {
        return;
    };
    plan.tracks_added = p.tracks_added;
    plan.tracks_updated = p.tracks_updated;
    plan.tracks_removed = 0;
    plan.playlists_added = p.crates_added;
    plan.playlists_updated = p.crates_updated;
    plan.playlists_removed = 0;
}

fn job_fail(key: &'static str) -> impl Fn(&dyn std::fmt::Display) -> cf_jobs::JobError {
    move |e| cf_jobs::JobError::failed(key, e.to_string())
}

fn blocked(reason: &'static str) -> cf_jobs::JobError {
    cf_jobs::JobError::failed("errors.sync_blocked", reason)
}

/// Backup of every legacy file as it was (SAFE-01), from the bytes the preflight just checked,
/// into `<backups>/<ms>-_Serato_/`. Returns that folder's name.
fn backup_serato(originals: &[(String, &[u8])], backups: &Path) -> std::io::Result<String> {
    let name = format!("{}-_Serato_", now_ms());
    let dir = backups.join(&name);
    for (rel, bytes) in originals {
        let to = dir.join(rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&to)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    Ok(name)
}

/// Serato export (docs/formats/serato.md §10.6): preflight (supported schema, auto import on,
/// legacy files exactly as Serato last saw them) → backup of every legacy file → write the
/// changed files (temp + rename) → read back and compare → restore on any mismatch. Serato
/// imports the files when it next opens; we never touch its SQLite databases.
fn export_serato(
    ctx: &cf_jobs::JobCtx,
    ours: &Snapshot,
    opts: &SyncOptions,
    dir: &Path,
    backups: &Path,
) -> Result<ExportReport, cf_jobs::JobError> {
    let read = read_serato(dir).map_err(|e| job_fail("errors.sync_read_failed")(&e))?;
    if cf_formats::sync::version_support(DjApp::Serato, read.snap.version.as_deref())
        == Support::Unknown
    {
        return Err(blocked("unknown target version"));
    }
    let Some(lib) = read.db.as_ref() else {
        return Err(blocked("unknown target version"));
    };
    if lib.autosync_disabled {
        return Err(blocked("Serato auto import is off"));
    }
    if !cf_formats::serato::out_of_sync(&read.files, lib).is_empty() {
        return Err(blocked(
            "Serato has changes it has not imported yet: open and quit Serato first",
        ));
    }
    let (converted, _) = cf_formats::sync::convert(ours, Some(&read.snap), DjApp::Serato, opts);
    if !cf_formats::sync::sanity(&converted).is_empty() {
        return Err(blocked("sanity checks failed"));
    }
    let plan = cf_formats::serato::write(&converted, &read.files, &read.root)
        .map_err(|e| job_fail("errors.sync_write_failed")(&e))?;
    ctx.checkpoint()?;

    let originals = cf_formats::serato::entries(&read.files);
    let backup_name =
        backup_serato(&originals, backups).map_err(|e| job_fail("errors.backup_failed")(&e))?;
    ctx.checkpoint()?;

    let (verify, rolled_back) =
        apply_serato_files(dir, &plan.files, &originals, |d| read_serato(d).is_ok());
    Ok(ExportReport {
        open_app_to_finish: verify.ok && !plan.files.is_empty(),
        verify,
        rolled_back,
        backup_file: backup_name,
        remove_in_rekordbox: Vec::new(),
        other_drive: u32::try_from(plan.other_drive.len()).unwrap_or(u32::MAX),
    })
}

/// Serato: write the planned files → verify every one reads back byte for byte and the folder
/// still parses (`parses`, a parameter so the gate can force a mismatch) → on a mismatch put each
/// planned file back to its original bytes, or remove it when it is new (SAFE-02). Returns the
/// report and whether a restore happened and succeeded.
fn apply_serato_files(
    dir: &Path,
    files: &[(String, Vec<u8>)],
    originals: &[(String, &[u8])],
    parses: impl FnOnce(&Path) -> bool,
) -> (VerifyReport, bool) {
    let original_of = |rel: &str| {
        originals
            .iter()
            .find(|(r, _)| r.to_lowercase() == rel.to_lowercase())
            .map(|(_, b)| *b)
    };
    let restore = || {
        let mut ok = true;
        for (rel, _) in files {
            let path = dir.join(rel);
            ok &= match original_of(rel) {
                Some(bytes) => replace_file(&path, |w| w.write_all(bytes)).is_ok(),
                None => std::fs::remove_file(&path).is_ok() || !path.exists(),
            };
        }
        ok
    };
    let mut written = Ok(());
    for (rel, bytes) in files {
        let path = dir.join(rel);
        written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| replace_file(&path, |w| w.write_all(bytes)));
        if written.is_err() {
            break;
        }
    }
    let verify = if let Err(e) = written {
        tracing::warn!(error = %e, "serato write failed");
        VerifyReport {
            ok: false,
            mismatches: vec!["sync.verify.unreadable".into()],
        }
    } else {
        let mut mismatches = Vec::new();
        let differ = files
            .iter()
            .filter(|(rel, bytes)| read_capped(&dir.join(rel)).ok().as_deref() != Some(bytes))
            .count();
        if differ > 0 {
            mismatches.push(format!("sync.verify.fileContents:{differ}"));
        }
        if !parses(dir) {
            mismatches.push("sync.verify.unreadable".into());
        }
        VerifyReport {
            ok: mismatches.is_empty(),
            mismatches,
        }
    };
    let rolled_back = !verify.ok && restore();
    (verify, rolled_back)
}

/// Write → verify by reading back (SAFE-02) → restore `original` byte for byte on a mismatch
/// (or remove the file when there was none). `verify` is a parameter so the gate can force a
/// mismatch. Returns the report and whether a restore happened and succeeded.
fn write_verify_restore(
    app: DjApp,
    converted: &Snapshot,
    original: Option<&[u8]>,
    mirror: bool,
    path: &Path,
    verify: impl FnOnce(&Snapshot, &Path) -> VerifyReport,
) -> std::io::Result<(VerifyReport, bool)> {
    write_target(app, converted, original, mirror, path)?;
    let report = verify(converted, path);
    let mut rolled_back = false;
    if !report.ok {
        rolled_back = match original {
            Some(bytes) => replace_file(path, |w| w.write_all(bytes)).is_ok(),
            None => std::fs::remove_file(path).is_ok(),
        };
    }
    Ok((report, rolled_back))
}

/// Export to a single-file target (XML/NML): backup → write → verify → restore on mismatch.
fn export_file(
    ctx: &cf_jobs::JobCtx,
    db: &cf_db::Db,
    app: DjApp,
    ours: &Snapshot,
    opts: &SyncOptions,
    path: &Path,
    backups: &Path,
) -> Result<ExportReport, cf_jobs::JobError> {
    let original = std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.file_type().is_file())
        .map(|_| read_capped(path))
        .transpose()
        .map_err(|e| job_fail("errors.sync_read_failed")(&e))?;
    let theirs = theirs(app, path);
    // SAFE-06: an unknown target version is read-only, never rewritten blindly.
    if let Some(t) = &theirs
        && cf_formats::sync::version_support(app, t.version.as_deref()) == Support::Unknown
    {
        return Err(cf_jobs::JobError::failed(
            "errors.sync_blocked",
            "unknown target version",
        ));
    }
    let (converted, _) = cf_formats::sync::convert(ours, theirs.as_ref(), app, opts);
    if !cf_formats::sync::sanity(&converted).is_empty() {
        return Err(cf_jobs::JobError::failed(
            "errors.sync_blocked",
            "sanity checks failed",
        ));
    }
    ctx.checkpoint()?;
    // Backup of the target as it was (SAFE-01).
    let mut backup_file = String::new();
    if let Some(bytes) = &original {
        std::fs::create_dir_all(backups).map_err(|e| job_fail("errors.backup_failed")(&e))?;
        let (name, _) = names(path);
        backup_file = format!("{}-{name}", now_ms());
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(backups.join(&backup_file))
            .map_err(|e| job_fail("errors.backup_failed")(&e))?;
        f.write_all(bytes)
            .map_err(|e| job_fail("errors.backup_failed")(&e))?;
    }
    // Last chance for a UI Cancel to stop before the target is touched.
    ctx.checkpoint()?;
    let (verify, rolled_back) = write_verify_restore(
        app,
        &converted,
        original.as_deref(),
        opts.mirror,
        path,
        |expected, p| match parse(Some(app), SourceKind::Library, p) {
            Ok(actual) => cf_formats::sync::verify(expected, &actual),
            Err(_) => VerifyReport {
                ok: false,
                mismatches: vec!["sync.verify.unreadable".into()],
            },
        },
    )
    .map_err(|e| job_fail("errors.sync_write_failed")(&e))?;
    let remove_in_rekordbox = if app == DjApp::Rekordbox {
        db.archived_linked(app).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(ExportReport {
        verify,
        rolled_back,
        backup_file,
        remove_in_rekordbox,
        open_app_to_finish: false,
        other_drive: 0,
    })
}

/// Exports to the chosen target: running check → target backup → write (temp + rename) →
/// verify → restore the backup on a mismatch (SAFE-01/02). Write job; see [`sync_last_report`].
#[tauri::command]
#[specta::specta]
pub(crate) fn sync_export(
    state: State<'_, AppState>,
    app: DjApp,
    lists: Option<Vec<f64>>,
) -> Result<u32, ApiError> {
    let path = target_path(&state, app)?;
    let lists = lists.map(ids_from).transpose()?;
    let opts = sync_options_get(state.clone(), app);
    let db = Arc::clone(&state.db);
    let cell = Arc::clone(&state.sync);
    let backups = state
        .backup_dir
        .parent()
        .map_or_else(|| state.backup_dir.clone(), Path::to_path_buf)
        .join(app.key());
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::Sync,
            cf_jobs::JobMode::Write,
            "jobs.syncExport",
            move |ctx| {
                if is_running(app) {
                    return Err(job_fail("errors.sync_app_running")(&app_name(app)));
                }
                let ours = ours(&db, app, lists.as_deref(), &opts)
                    .map_err(|e| job_fail("errors.internal")(&e))?;
                // Remember what went out, so importing it back merges instead of duplicating.
                let note = |report: &ExportReport| {
                    if report.verify.ok
                        && !report.rolled_back
                        && let Err(e) = db.note_export(app, lists.as_deref())
                    {
                        tracing::warn!(error = %e, "could not record the exported lists");
                    }
                };
                let report = if app == DjApp::Serato {
                    export_serato(ctx, &ours, &opts, &path, &backups)?
                } else {
                    export_file(ctx, &db, app, &ours, &opts, &path, &backups)?
                };
                note(&report);
                lock(&cell).report = Some(report);
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

#[tauri::command]
#[specta::specta]
pub(crate) fn sync_last_report(state: State<'_, AppState>) -> Option<ExportReport> {
    lock(&state.sync).report.clone()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod gate_safety {
    //! Release gate step 3 (SAFE-01/02): a verify mismatch restores the target byte for byte.
    use super::*;
    use cf_core::snapshot::SnapTrack;

    fn snap(titles: &[&str]) -> Snapshot {
        Snapshot {
            tracks: titles
                .iter()
                .map(|t| SnapTrack {
                    external_id: format!("/m/{t}.mp3"),
                    path: Some(format!("/m/{t}.mp3")),
                    title: Some((*t).to_owned()),
                    ..SnapTrack::default()
                })
                .collect(),
            ..Snapshot::default()
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cf-gate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn serato_mismatch_restores_files_and_removes_new_ones() {
        let d = dir("serato");
        let existing = d.join("Subcrates").join("A.crate");
        std::fs::create_dir_all(existing.parent().unwrap()).unwrap();
        let before = b"original crate bytes".to_vec();
        std::fs::write(&existing, &before).unwrap();
        let originals = vec![("Subcrates/A.crate".to_owned(), before.as_slice())];
        let files = vec![
            ("Subcrates/A.crate".to_owned(), b"new crate".to_vec()),
            ("Subcrates/B.crate".to_owned(), b"brand new".to_vec()),
        ];
        let (report, rolled_back) = apply_serato_files(&d, &files, &originals, |_| false);
        assert!(!report.ok);
        assert!(rolled_back);
        assert_eq!(std::fs::read(&existing).unwrap(), before);
        assert!(!d.join("Subcrates").join("B.crate").exists());

        let (report, rolled_back) = apply_serato_files(&d, &files, &originals, |_| true);
        assert!(report.ok, "{:?}", report.mismatches);
        assert!(!rolled_back);
        assert_eq!(std::fs::read(&existing).unwrap(), b"new crate");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn failing(_: &Snapshot, _: &Path) -> VerifyReport {
        VerifyReport {
            ok: false,
            mismatches: vec!["sync.verify.forced".into()],
        }
    }

    #[test]
    fn verify_mismatch_restores_original_bytes() {
        for (app, file) in [
            (DjApp::Rekordbox, "rekordbox.xml"),
            (DjApp::Traktor, "collection.nml"),
        ] {
            let d = dir(app.key());
            let path = d.join(file);
            // The target as the DJ app last saved it (written by our own adapter).
            write_target(app, &snap(&["old"]), None, false, &path).unwrap();
            let before = std::fs::read(&path).unwrap();

            let (report, rolled_back) = write_verify_restore(
                app,
                &snap(&["old", "new"]),
                Some(&before),
                false,
                &path,
                failing,
            )
            .unwrap();
            assert!(!report.ok && rolled_back, "{app:?}");
            assert_eq!(
                std::fs::read(&path).unwrap(),
                before,
                "{app:?} byte-identical"
            );

            // A real read-back comparison that disagrees (expected differs from what was written).
            let other = snap(&["somebody else"]);
            let (report, rolled_back) = write_verify_restore(
                app,
                &snap(&["old", "new"]),
                Some(&before),
                false,
                &path,
                |_, p| {
                    let actual = parse(Some(app), SourceKind::Library, p).unwrap();
                    cf_formats::sync::verify(&other, &actual)
                },
            )
            .unwrap();
            assert!(!report.ok && rolled_back, "{app:?} real mismatch");
            assert_eq!(std::fs::read(&path).unwrap(), before);

            // No leftover temp files next to the target.
            let names: Vec<_> = std::fs::read_dir(&d)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            assert_eq!(names.len(), 1, "{names:?}");

            // A matching verify keeps the new file.
            let (report, rolled_back) = write_verify_restore(
                app,
                &snap(&["old", "new"]),
                Some(&before),
                false,
                &path,
                |expected, p| {
                    let actual = parse(Some(app), SourceKind::Library, p).unwrap();
                    cf_formats::sync::verify(expected, &actual)
                },
            )
            .unwrap();
            assert!(report.ok, "{:?}", report.mismatches);
            assert!(!rolled_back);
            assert_ne!(std::fs::read(&path).unwrap(), before);
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn mismatch_on_a_new_target_removes_it() {
        let d = dir("fresh");
        let path = d.join("rekordbox.xml");
        let (_, rolled_back) =
            write_verify_restore(DjApp::Rekordbox, &snap(&["a"]), None, false, &path, failing)
                .unwrap();
        assert!(rolled_back && !path.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn merge_never_deletes_and_mirror_needs_the_flag() {
        let theirs = snap(&["keep", "extra"]);
        let ours = snap(&["keep"]);
        let (_, merge) = cf_formats::sync::convert(
            &ours,
            Some(&theirs),
            DjApp::Rekordbox,
            &SyncOptions::default(),
        );
        assert_eq!((merge.tracks_removed, merge.playlists_removed), (0, 0));
        let mirror_opts = SyncOptions {
            mirror: true,
            ..SyncOptions::default()
        };
        let (_, mirror) =
            cf_formats::sync::convert(&ours, Some(&theirs), DjApp::Rekordbox, &mirror_opts);
        assert_eq!(mirror.tracks_removed, 1);

        // Traktor: the entry only the target has survives a Merge write, goes in Mirror.
        let d = dir("mirror");
        let path = d.join("collection.nml");
        write_target(DjApp::Traktor, &theirs, None, false, &path).unwrap();
        let original = std::fs::read(&path).unwrap();
        for (mirror, expect_extra) in [(false, true), (true, false)] {
            let p = d.join(format!("out-{mirror}.nml"));
            std::fs::copy(&path, &p).unwrap();
            write_target(DjApp::Traktor, &ours, Some(&original), mirror, &p).unwrap();
            let text = std::fs::read_to_string(&p).unwrap();
            assert_eq!(text.contains("extra.mp3"), expect_extra, "mirror={mirror}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}

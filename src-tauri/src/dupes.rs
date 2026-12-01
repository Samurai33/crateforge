//! Find Duplicates (DD-01..06/08, LIB-16): scan as a job, results with a keeper per group picked
//! by ordered criteria, merge (transfer playlists/cues/tags/history, losers to Archive) as one
//! undoable write job, ignore list, archive.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::{
    dupes::{DupeRow, FactsRow, Hash, MergeOptions},
    edit::{EditField, MAX_EDIT_TRACKS},
};
use cf_dedupe::{
    Criterion, Facts, Group, Item, MIN_THRESHOLD, MatchError, MatchOptions, ScanKind, exact_groups,
    match_items,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::State;

use crate::{
    commands::{blocking, exclusive, ids_from, track_id},
    state::{AppState, TrackFiles},
};

/// Most groups a result returns (the rest after merging these).
const MAX_GROUPS: usize = 5_000;
const MAX_FOLDERS: usize = 64;
const MAX_FOLDER_LEN: usize = 1024;

/// Tags a `tags` scan may compare (a closed set, read from [`DupeRow`]).
const TAG_FIELDS: &[EditField] = &[
    EditField::Title,
    EditField::Artist,
    EditField::Remixer,
    EditField::Album,
    EditField::Genre,
    EditField::Label,
    EditField::Comment,
    EditField::Year,
];

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DupeScanOptions {
    pub kind: ScanKind,
    pub matching: MatchOptions,
    /// Fields of a `tags` scan, in order (default artist, title, remixer).
    pub tags: Vec<EditField>,
    /// Tracks under these folders always win and are never merged away (DD-06).
    pub reference_folders: Vec<String>,
    /// Tracks under these folders are left out of the scan (DD-06).
    pub excluded_folders: Vec<String>,
}

/// The last scan's groups (reference = engine's reference, not yet the keeper).
#[derive(Debug, Default)]
pub(crate) struct DupeScan {
    scanned_at: Option<i64>,
    kind: Option<ScanKind>,
    groups: Vec<Group>,
    reference_folders: Vec<String>,
}

pub(crate) type DupeScanCell = Arc<Mutex<DupeScan>>;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DupeMember {
    pub facts: FactsRow,
    /// Match with the group's reference (100 for the keeper itself when it is the reference).
    pub score: u8,
    pub in_reference: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DupeGroupView {
    /// Index into `members` of the keeper chosen by the criteria.
    pub keeper: u32,
    pub members: Vec<DupeMember>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DupeResults {
    pub scanned_at: Option<f64>,
    pub kind: Option<ScanKind>,
    /// Groups in total (only the first [`MAX_GROUPS`] are in `groups`).
    pub total: u32,
    pub groups: Vec<DupeGroupView>,
}

/// Lowercase, forward slashes, trailing slash: for prefix tests only (no filesystem access).
fn folder_key(p: &str) -> String {
    let mut s = p.replace('\\', "/").to_lowercase();
    if !s.ends_with('/') {
        s.push('/');
    }
    s
}

fn under(path: &str, folders: &[String]) -> bool {
    let p = path.replace('\\', "/").to_lowercase();
    folders.iter().any(|f| p.starts_with(f.as_str()))
}

fn check_folders(list: &[String]) -> Result<Vec<String>, ApiError> {
    if list.len() > MAX_FOLDERS
        || list
            .iter()
            .any(|f| f.trim().is_empty() || f.len() > MAX_FOLDER_LEN)
    {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "folder list out of range",
        ));
    }
    Ok(list.iter().map(|f| folder_key(f.trim())).collect())
}

fn tag_text(row: &DupeRow, f: EditField) -> String {
    let v = match f {
        EditField::Title => &row.title,
        EditField::Artist => &row.artist,
        EditField::Remixer => &row.remixer,
        EditField::Album => &row.album,
        EditField::Genre => &row.genre,
        EditField::Label => &row.label,
        EditField::Comment => &row.comment,
        EditField::Year => &row.year,
        _ => return String::new(),
    };
    v.clone().unwrap_or_default()
}

fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(s, _)| s).to_owned()
}

/// `(partial, full)` hashes of one file.
type HashPair = (Option<Hash>, Option<Hash>);

/// What the scan saw for one file: cached hashes, size and mtime (the cache is only saved for
/// the file it was computed from).
#[derive(Clone, Copy)]
struct Seen {
    partial: Option<Hash>,
    full: Option<Hash>,
    size: u64,
    mtime: Option<i64>,
}

/// Hashes for an exact scan: cached ones from the row, missing ones computed (and saved after).
struct Hasher<'a> {
    files: TrackFiles,
    seen: HashMap<i64, Seen>,
    computed: Mutex<HashMap<i64, HashPair>>,
    cancelled: &'a (dyn Fn() -> bool + Sync),
}

impl Hasher<'_> {
    fn get(&self, id: i64, full: bool) -> Option<Hash> {
        if (self.cancelled)() {
            return None;
        }
        let seen = self.seen.get(&id).copied()?;
        let have = if full { seen.full } else { seen.partial };
        if have.is_some() {
            return have;
        }
        {
            let done = self.computed.lock().unwrap_or_else(PoisonError::into_inner);
            let slot = done.get(&id).and_then(|e| if full { e.1 } else { e.0 });
            if slot.is_some() {
                return slot;
            }
        }
        let (mut file, _) = self.files.open(id).ok()?;
        let hash = if full {
            cf_scan::hash::full_hash(&mut file, self.cancelled).ok()??
        } else {
            cf_scan::hash::partial_hash(&mut file, seen.size).ok()?
        };
        let mut done = self.computed.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = done.entry(id).or_insert((None, None));
        if full {
            entry.1 = Some(hash);
        } else {
            entry.0 = Some(hash);
        }
        Some(hash)
    }
}

fn match_error(e: MatchError) -> cf_jobs::JobError {
    match e {
        MatchError::Cancelled => cf_jobs::JobError::Cancelled,
        MatchError::TooManyMatches => cf_jobs::JobError::failed("errors.dupes_too_many", e),
        MatchError::ThresholdTooLow => cf_jobs::JobError::failed("errors.invalid_input", e),
    }
}

/// Exact-file scan: size → partial hash → full hash; newly computed hashes go to the cache.
fn exact_scan(
    db: &cf_db::Db,
    files: &TrackFiles,
    rows: &[DupeRow],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Group>, cf_jobs::JobError> {
    let items: Vec<(i64, u64)> = rows
        .iter()
        .filter(|r| !r.missing)
        .filter_map(|r| Some((r.id, u64::try_from(r.file_size?).ok()?)))
        .collect();
    let hasher = Hasher {
        files: files.clone(),
        seen: rows
            .iter()
            .filter_map(|r| {
                Some((
                    r.id,
                    Seen {
                        partial: r.hash_partial,
                        full: r.file_hash,
                        size: u64::try_from(r.file_size?).ok()?,
                        mtime: r.file_mtime,
                    },
                ))
            })
            .collect(),
        computed: Mutex::default(),
        cancelled,
    };
    let groups = exact_groups(
        &items,
        &|id| hasher.get(id, false),
        &|id| hasher.get(id, true),
        cancelled,
    );
    let fresh: Vec<_> = {
        let computed = hasher
            .computed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        computed
            .iter()
            .filter_map(|(id, (p, f))| {
                let seen = hasher.seen.get(id)?;
                Some((*id, i64::try_from(seen.size).ok(), seen.mtime, *p, *f))
            })
            .collect()
    };
    // Hashes computed before a cancel are still right: keep them.
    if !fresh.is_empty() {
        // A cache: failing to save it doesn't fail the scan.
        if let Err(e) = db.set_hashes(&fresh) {
            tracing::warn!(error = %e, "failed to cache file hashes");
        }
    }
    groups.map_err(match_error)
}

/// Runs a scan (in a read job). Returns the groups found.
fn run_scan(
    db: &cf_db::Db,
    files: &TrackFiles,
    opts: &DupeScanOptions,
    excluded: &[String],
    ctx: &cf_jobs::JobCtx,
) -> Result<Vec<Group>, cf_jobs::JobError> {
    let failed = |e: cf_db::DbError| cf_jobs::JobError::failed("errors.internal", e);
    let rows: Vec<DupeRow> = db
        .dupe_rows()
        .map_err(failed)?
        .into_iter()
        .filter(|r| !under(&r.path, excluded))
        .collect();
    ctx.checkpoint()?;
    let cancelled = || ctx.checkpoint().is_err();
    let groups = match opts.kind {
        ScanKind::Exact => exact_scan(db, files, &rows, &cancelled)?,
        kind => {
            let fields: Vec<EditField> = if opts.tags.is_empty() {
                vec![EditField::Artist, EditField::Title, EditField::Remixer]
            } else {
                opts.tags.clone()
            };
            let items: Vec<Item> = rows
                .iter()
                .map(|r| Item {
                    id: r.id,
                    fields: if kind == ScanKind::Tags {
                        fields.iter().map(|f| tag_text(r, *f)).collect()
                    } else {
                        vec![stem(&r.path)]
                    },
                    duration_ms: r.duration_ms,
                })
                .collect();
            match_items(kind, &items, &opts.matching, &cancelled).map_err(match_error)?
        }
    };
    ctx.checkpoint()?;
    // Ignored pairs (DD-05): drop members ignored against their reference.
    let ignored: HashSet<(i64, i64)> = db
        .dupe_ignored_pairs()
        .map_err(failed)?
        .into_iter()
        .collect();
    #[allow(clippy::cast_possible_truncation)] // ids come from i64 rowids
    let pair = |a: f64, b: f64| {
        let (a, b) = (a as i64, b as i64);
        if a < b { (a, b) } else { (b, a) }
    };
    Ok(groups
        .into_iter()
        .filter_map(|mut g| {
            g.members
                .retain(|m| !ignored.contains(&pair(g.reference, m.id)));
            (!g.members.is_empty()).then_some(g)
        })
        .collect())
}

/// Starts a scan; results land in [`dupes_results`]. Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn dupes_scan(
    state: State<'_, AppState>,
    options: DupeScanOptions,
) -> Result<u32, ApiError> {
    if !(MIN_THRESHOLD..=100).contains(&options.matching.threshold)
        || options.tags.len() > TAG_FIELDS.len()
        || options.tags.iter().any(|f| !TAG_FIELDS.contains(f))
    {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "invalid scan options",
        ));
    }
    let excluded = check_folders(&options.excluded_folders)?;
    let reference = check_folders(&options.reference_folders)?;
    let db = Arc::clone(&state.db);
    let files = state.files();
    let cell = Arc::clone(&state.dupe_scan);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::FindDupes,
            cf_jobs::JobMode::Read,
            "jobs.dupeScan",
            move |ctx| {
                let groups = run_scan(&db, &files, &options, &excluded, ctx)?;
                let mut scan = cell.lock().unwrap_or_else(PoisonError::into_inner);
                *scan = DupeScan {
                    scanned_at: Some(now_ms()),
                    kind: Some(options.kind),
                    groups,
                    reference_folders: reference,
                };
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

fn facts(f: &FactsRow, in_reference: bool) -> Facts {
    #[allow(clippy::cast_possible_truncation)] // ids, ms and sizes come from i64 columns
    Facts {
        id: f.id as i64,
        in_reference,
        format: f.format.clone(),
        bitrate: f.bitrate.map(i64::from),
        sample_rate: f.sample_rate.map(i64::from),
        duration_ms: f.duration_ms.map(|d| d as i64),
        cues: f.cue_count,
        has_grid: f.has_beatgrid,
        playlists: f.playlist_count,
        play_count: i64::from(f.play_count),
        date_added: f.date_added as i64,
        path: Some(f.path.clone()),
        missing: f.missing,
    }
}

/// The last scan's groups with track details and a keeper picked by `criteria` (empty = default).
#[tauri::command]
#[specta::specta]
pub(crate) async fn dupes_results(
    state: State<'_, AppState>,
    criteria: Vec<Criterion>,
) -> Result<DupeResults, ApiError> {
    if criteria.len() > 32 {
        return Err(ApiError::new(ErrorCode::InvalidInput, "too many criteria"));
    }
    let db = Arc::clone(&state.db);
    let cell = Arc::clone(&state.dupe_scan);
    blocking(move || {
        let (scanned_at, kind, groups, reference) = {
            let scan = cell.lock().unwrap_or_else(PoisonError::into_inner);
            (
                scan.scanned_at,
                scan.kind,
                scan.groups.clone(),
                scan.reference_folders.clone(),
            )
        };
        let total = u32::try_from(groups.len()).unwrap_or(u32::MAX);
        // At most MAX_GROUPS groups and MAX_EDIT_TRACKS tracks (facts are read in one query).
        let mut budget = MAX_EDIT_TRACKS;
        let groups: Vec<Group> = groups
            .into_iter()
            .take(MAX_GROUPS)
            .take_while(|g| {
                let n = 1 + g.members.len();
                let fits = n <= budget;
                budget = budget.saturating_sub(n);
                fits
            })
            .collect();
        #[allow(clippy::cast_possible_truncation)]
        let ids: Vec<i64> = groups
            .iter()
            .flat_map(|g| std::iter::once(g.reference).chain(g.members.iter().map(|m| m.id)))
            .map(|id| id as i64)
            .collect();
        let by_id: HashMap<i64, FactsRow> = if ids.is_empty() {
            HashMap::new()
        } else {
            #[allow(clippy::cast_possible_truncation)]
            db.dupe_facts(&ids)?
                .into_iter()
                .map(|f| (f.id as i64, f))
                .collect()
        };
        let criteria = if criteria.is_empty() {
            cf_dedupe::DEFAULT_CRITERIA.to_vec()
        } else {
            criteria
        };
        #[allow(clippy::cast_possible_truncation)]
        let views = groups
            .iter()
            .filter_map(|g| {
                let mut members: Vec<DupeMember> = std::iter::once((g.reference, 100))
                    .chain(g.members.iter().map(|m| (m.id, m.score)))
                    .filter_map(|(id, score)| {
                        let f = by_id.get(&(id as i64))?.clone();
                        let in_reference = under(&f.path, &reference);
                        Some(DupeMember {
                            facts: f,
                            score,
                            in_reference,
                        })
                    })
                    .collect();
                if members.len() < 2 {
                    return None;
                }
                let all: Vec<Facts> = members
                    .iter()
                    .map(|m| facts(&m.facts, m.in_reference))
                    .collect();
                let keeper = cf_dedupe::pick_keeper(&all, &criteria).unwrap_or(0);
                // Keeper first: the UI lists it on top.
                members.swap(0, keeper);
                Some(DupeGroupView { keeper: 0, members })
            })
            .collect();
        #[allow(clippy::cast_precision_loss)]
        Ok(DupeResults {
            scanned_at: scanned_at.map(|t| t as f64),
            kind,
            total,
            groups: views,
        })
    })
    .await
}

/// Merges groups `(keeper, dupes)` as one undoable write job (backup first): playlists, cues,
/// tags, history and app links move to the keeper; the dupes go to Archive. Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) fn dupes_merge(
    state: State<'_, AppState>,
    groups: Vec<(f64, Vec<f64>)>,
    options: MergeOptions,
) -> Result<u32, ApiError> {
    let mut parsed = Vec::with_capacity(groups.len());
    let mut n = 0usize;
    for (keeper, dupes) in groups {
        n += 1 + dupes.len();
        if n > MAX_EDIT_TRACKS {
            return Err(ApiError::new(ErrorCode::InvalidInput, "too many tracks"));
        }
        parsed.push((track_id(keeper)?, ids_from(dupes)?));
    }
    if parsed.is_empty() {
        return Err(ApiError::new(ErrorCode::InvalidInput, "nothing to merge"));
    }
    let db = Arc::clone(&state.db);
    let cell = Arc::clone(&state.dupe_scan);
    state
        .jobs
        .spawn(
            cf_jobs::JobKind::FindDupes,
            cf_jobs::JobMode::Write,
            "jobs.mergeDuplicates",
            move |ctx| {
                // Reference folders are never merged away (DD-06), whatever the webview sent.
                let reference = cell
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .reference_folders
                    .clone();
                if !reference.is_empty() {
                    let dupes: Vec<i64> =
                        parsed.iter().flat_map(|(_, d)| d.iter().copied()).collect();
                    let protected = db
                        .tracks_under(&dupes, &reference)
                        .map_err(|e| cf_jobs::JobError::failed("errors.internal", e))?;
                    if !protected.is_empty() {
                        return Err(cf_jobs::JobError::failed(
                            "errors.dupes_reference",
                            cf_db::DbError::Invalid(
                                "a reference-folder track can't be merged away",
                            ),
                        ));
                    }
                }
                let report = db
                    .merge_duplicates(&parsed, &options, now_ms(), &|| ctx.checkpoint().is_err())
                    .map_err(|e| match e {
                        cf_db::DbError::Cancelled => cf_jobs::JobError::Cancelled,
                        other => cf_jobs::JobError::failed("errors.edit_failed", other),
                    })?;
                tracing::info!(
                    groups = report.groups,
                    archived = report.archived,
                    "duplicates merged"
                );
                // Merged tracks leave the results.
                let gone: HashSet<i64> = parsed
                    .iter()
                    .flat_map(|(k, d)| std::iter::once(*k).chain(d.iter().copied()))
                    .collect();
                let mut scan = cell.lock().unwrap_or_else(PoisonError::into_inner);
                #[allow(clippy::cast_possible_truncation)]
                scan.groups.retain(|g| {
                    !gone.contains(&(g.reference as i64))
                        && !g.members.iter().any(|m| gone.contains(&(m.id as i64)))
                });
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// Never report these pairs again (DD-05). Each pair is `(a, b)` track ids.
#[tauri::command]
#[specta::specta]
pub(crate) async fn dupes_ignore(
    state: State<'_, AppState>,
    pairs: Vec<(f64, f64)>,
) -> Result<u32, ApiError> {
    if pairs.is_empty() || pairs.len() > MAX_EDIT_TRACKS {
        return Err(ApiError::new(
            ErrorCode::InvalidInput,
            "pair count out of range",
        ));
    }
    let pairs = pairs
        .into_iter()
        .map(|(a, b)| {
            let (a, b) = (track_id(a)?, track_id(b)?);
            if a == b {
                return Err(ApiError::new(
                    ErrorCode::InvalidInput,
                    "a track can't be its own duplicate",
                ));
            }
            Ok(if a < b { (a, b) } else { (b, a) })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    let cell = Arc::clone(&state.dupe_scan);
    let set: HashSet<(i64, i64)> = pairs.iter().copied().collect();
    let n = exclusive(&state, move |db| db.add_dupe_ignores(&pairs)).await?;
    // Drop them from the shown results right away.
    let mut scan = cell.lock().unwrap_or_else(PoisonError::into_inner);
    #[allow(clippy::cast_possible_truncation)]
    for g in &mut scan.groups {
        let r = g.reference as i64;
        g.members.retain(|m| {
            let id = m.id as i64;
            !set.contains(&if r < id { (r, id) } else { (id, r) })
        });
    }
    scan.groups.retain(|g| !g.members.is_empty());
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// Forgets the whole ignore list.
#[tauri::command]
#[specta::specta]
pub(crate) async fn dupes_clear_ignores(state: State<'_, AppState>) -> Result<u32, ApiError> {
    exclusive(&state, cf_db::Db::clear_dupe_ignores)
        .await
        .map(|pairs| u32::try_from(pairs.len()).unwrap_or(u32::MAX))
}

/// Archives (or brings back) tracks: hidden from lists without deleting anything (LIB-16).
#[tauri::command]
#[specta::specta]
pub(crate) async fn tracks_archive(
    state: State<'_, AppState>,
    track_ids: Vec<f64>,
    archived: bool,
) -> Result<u32, ApiError> {
    let ids = ids_from(track_ids)?;
    exclusive(&state, move |db| {
        db.archive_tracks(&ids, archived, now_ms())
    })
    .await
    .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Shows the track's file in Finder / Explorer (`tauri-plugin-opener`'s Rust API only; nothing
/// is exposed to the webview, SECURITY.md §4). The path is checked through `fs_guard`.
#[tauri::command]
#[specta::specta]
pub(crate) async fn track_reveal(state: State<'_, AppState>, track: f64) -> Result<(), ApiError> {
    let id = track_id(track)?;
    let files = state.files();
    tauri::async_runtime::spawn_blocking(move || {
        let (path, _) = files.path(id)?;
        tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| {
            tracing::info!(error = %e, "reveal failed");
            ApiError::new(ErrorCode::NotFound, "The file can't be shown.")
        })
    })
    .await
    .map_err(crate::commands::join_error)?
}

//! Rolling library backups and restore (SYS-01).
//!
//! A backup is a `VACUUM INTO` snapshot, zstd-compressed, named `<ms>-<kind>.db.zst` with kind
//! `job<id>` (before a write job), `daily` or `manual`. Older uncompressed `<ms>-job<id>.db` files
//! still list, restore and prune. Only files matching these exact names are ever touched, and the
//! webview only ever sends such a bare name back (never a path).

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::{
    collections::HashSet,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use anyhow::Context as _;
use cf_core::{ApiError, ErrorCode, time::now_ms};
use cf_db::Db;
use cf_jobs::{JobError, JobKind, JobManager, JobMode};
use cf_scan::PathPolicy;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::{commands::join_error, state::AppState};

/// Automatic backups (before-change + daily) always kept, newest first.
const KEEP_NEWEST: usize = 20;
/// ...plus the newest automatic backup of each week for this many weeks.
const KEEP_WEEKS: i64 = 13;
const DAY_MS: i64 = 86_400_000;
const WEEK_MS: i64 = 7 * DAY_MS;
/// Zip-bomb guard: a restored backup may not decompress to more than
/// `max(RESTORE_FLOOR, 4 x the current library)`, bounded by [`RESTORE_CEILING`].
const RESTORE_FLOOR: u64 = 1024 * 1024 * 1024;
const RESTORE_CEILING: u64 = 4 * 1024 * 1024 * 1024;
/// Copy chunk while extracting; the job checks for cancellation every few chunks.
const CHUNK: usize = 1024 * 1024;
const ZSTD_LEVEL: i32 = 3;

/// Why a backup exists; shown in the restore list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum BackupKind {
    /// Taken automatically before a write job (`<ms>-job<id>`).
    BeforeChange,
    /// Taken once a day at startup.
    Daily,
    /// Taken by the user ("Back up now"); never pruned.
    Manual,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupInfo {
    /// The file name; the only handle the webview has (never a path).
    pub id: String,
    pub kind: BackupKind,
    /// Epoch ms.
    pub at: f64,
    /// Bytes on disk.
    pub size: f64,
    pub compressed: bool,
}

/// The `<kind>` part of a backup name.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Tag {
    Job(u32),
    Daily,
    Manual,
}

#[derive(Debug, PartialEq, Eq)]
struct Parsed {
    ts: i64,
    kind: BackupKind,
    compressed: bool,
}

/// Parses `<ms>-job<id>.db[.zst]`, `<ms>-daily.db[.zst]` and `<ms>-manual.db[.zst]`; anything else
/// (separators, `..`, signs, spaces, other suffixes) is `None`.
fn parse_name(name: &str) -> Option<Parsed> {
    let (stem, compressed) = match name.strip_suffix(".db.zst") {
        Some(stem) => (stem, true),
        None => (name.strip_suffix(".db")?, false),
    };
    let digits = |s: &str| !s.is_empty() && s.len() <= 15 && s.bytes().all(|b| b.is_ascii_digit());
    let (ts, rest) = stem.split_once('-')?;
    let kind = match rest {
        "daily" => BackupKind::Daily,
        "manual" => BackupKind::Manual,
        _ if digits(rest.strip_prefix("job")?) => BackupKind::BeforeChange,
        _ => return None,
    };
    if !digits(ts) {
        return None;
    }
    Some(Parsed {
        ts: ts.parse().ok()?,
        kind,
        compressed,
    })
}

fn file_name(ts: i64, tag: Tag) -> String {
    match tag {
        Tag::Job(id) => format!("{ts}-job{id}.db.zst"),
        Tag::Daily => format!("{ts}-daily.db.zst"),
        Tag::Manual => format!("{ts}-manual.db.zst"),
    }
}

/// Week index (Monday start, as ISO weeks): epoch day 0 was a Thursday.
fn week_of(ts: i64) -> i64 {
    (ts.div_euclid(DAY_MS) + 3).div_euclid(7)
}

/// Which automatic backups (given by timestamp) to delete: keep the newest [`KEEP_NEWEST`] and the
/// newest of each week within [`KEEP_WEEKS`]. Returns indices into `ts`.
fn select_expired(ts: &[i64], now: i64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..ts.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(ts[i]));
    let mut weeks = HashSet::new();
    let mut expired = Vec::new();
    for (rank, i) in order.into_iter().enumerate() {
        let newest_of_week = weeks.insert(week_of(ts[i]));
        let recent = ts[i] >= now - KEEP_WEEKS * WEEK_MS;
        if rank >= KEEP_NEWEST && !(newest_of_week && recent) {
            expired.push(i);
        }
    }
    expired
}

/// A policy approving only the backup folder.
fn policy_for(dir: &Path) -> anyhow::Result<PathPolicy> {
    let mut policy = PathPolicy::new();
    policy
        .add_root(dir)
        .map_err(|e| anyhow::anyhow!("approving backup folder: {e}"))?;
    Ok(policy)
}

/// All backups in `dir`, newest first.
fn list_in(dir: &Path) -> Vec<BackupInfo> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<BackupInfo> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let id = e.file_name().into_string().ok()?;
            let parsed = parse_name(&id)?;
            let meta = e.metadata().ok().filter(std::fs::Metadata::is_file)?;
            #[allow(clippy::cast_precision_loss)] // ms timestamps and sizes stay far below 2^53
            Some(BackupInfo {
                at: parsed.ts as f64,
                size: meta.len() as f64,
                kind: parsed.kind,
                compressed: parsed.compressed,
                id,
            })
        })
        .collect();
    out.sort_by(|a, b| b.at.total_cmp(&a.at).then_with(|| b.id.cmp(&a.id)));
    out
}

/// Timestamp (epoch ms) of the newest backup of any kind (LIB-15 shows its age).
pub(crate) fn newest_ts(dir: &Path) -> Option<i64> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| parse_name(e.file_name().to_str()?).map(|p| p.ts))
        .max()
}

/// A scratch file in the backups folder, removed (with SQLite side files) when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            let mut name = self.0.clone().into_os_string();
            name.push(suffix);
            let _ = std::fs::remove_file(name);
        }
    }
}

fn temp_name(what: &str) -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "{what}-{}-{}.part",
        now_ms(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// Snapshots the library into `dir` as `<ms>-<tag>.db.zst` and prunes old automatic backups.
/// The caller holds the write lock (the `BeforeWrite` hook or `try_exclusive`).
pub(crate) fn write_backup(
    db: &Db,
    dir: &Path,
    policy: &PathPolicy,
    tag: Tag,
) -> anyhow::Result<BackupInfo> {
    let ts = now_ms();
    let name = file_name(ts, tag);
    let target = policy
        .check_new(dir.join(&name))
        .map_err(|e| anyhow::anyhow!("backup target refused: {e}"))?;
    let snapshot = policy
        .check_new(dir.join(temp_name("snapshot")))
        .map_err(|e| anyhow::anyhow!("snapshot target refused: {e}"))?;
    let snapshot = TempFile(snapshot.as_path().to_path_buf());
    db.backup_to(snapshot.path()).context("snapshotting")?;

    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.as_path())
        .context("creating the backup file")?;
    let compressed = (|| -> anyhow::Result<()> {
        let mut src = std::io::BufReader::new(std::fs::File::open(snapshot.path())?);
        let mut w = std::io::BufWriter::new(&mut out);
        zstd::stream::copy_encode(&mut src, &mut w, ZSTD_LEVEL)?;
        w.flush()?;
        drop(w);
        out.sync_all()?;
        Ok(())
    })();
    drop(snapshot);
    if let Err(e) = compressed {
        let _ = std::fs::remove_file(target.as_path());
        return Err(e.context("compressing the backup"));
    }
    prune(dir, policy, &name);
    let size = std::fs::metadata(target.as_path()).map_or(0, |m| m.len());
    #[allow(clippy::cast_precision_loss)] // ms timestamps and sizes stay far below 2^53
    Ok(BackupInfo {
        id: name,
        kind: match tag {
            Tag::Job(_) => BackupKind::BeforeChange,
            Tag::Daily => BackupKind::Daily,
            Tag::Manual => BackupKind::Manual,
        },
        at: ts as f64,
        size: size as f64,
        compressed: true,
    })
}

/// Applies the retention policy to the automatic backups; never touches manual ones, other files
/// or `just_written`.
fn prune(dir: &Path, policy: &PathPolicy, just_written: &str) {
    let autos: Vec<BackupInfo> = list_in(dir)
        .into_iter()
        .filter(|b| b.kind != BackupKind::Manual)
        .collect();
    #[allow(clippy::cast_possible_truncation)] // ms timestamps parsed from file names fit i64
    let ts: Vec<i64> = autos.iter().map(|b| b.at as i64).collect();
    for i in select_expired(&ts, now_ms()) {
        let id = &autos[i].id;
        if id == just_written {
            continue;
        }
        if let Ok(guarded) = policy.check(dir.join(id))
            && !guarded.is_root()
            && let Err(e) = std::fs::remove_file(guarded.as_path())
        {
            tracing::warn!(error = %e, "failed to prune old backup");
        }
    }
}

/// Removes `.part` leftovers of an interrupted backup or restore. Caller holds the write lock.
fn remove_leftovers(dir: &Path, policy: &PathPolicy) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.filter_map(Result::ok) {
        let leftover = e.path().extension().is_some_and(|x| x == "part");
        if leftover && let Ok(g) = policy.check(e.path()) {
            let _ = std::fs::remove_file(g.as_path());
        }
    }
}

/// On startup (SYS-01): removes leftovers of an interrupted backup or restore, then takes a
/// `daily` backup if the newest backup is over 24 h old and the library has tracks. Runs on its
/// own thread; skips quietly while a write job holds the lock (that job takes its own snapshot).
pub(crate) fn spawn_daily(db: std::sync::Arc<Db>, jobs: JobManager, dir: PathBuf) {
    let spawned = std::thread::Builder::new()
        .name("daily-backup".into())
        .spawn(move || {
            let Ok(policy) = policy_for(&dir) else {
                return;
            };
            if newest_ts(&dir).is_some_and(|t| now_ms() - t < DAY_MS) {
                return;
            }
            if !db.has_tracks().unwrap_or(false) {
                return;
            }
            // Under the write lock, so the `.part` cleanup can't delete the scratch file of a
            // backup or restore that is running right now.
            let done = jobs.try_exclusive(|| {
                remove_leftovers(&dir, &policy);
                write_backup(&db, &dir, &policy, Tag::Daily)
            });
            if let Some(Err(e)) = done {
                tracing::warn!(error = %format!("{e:#}"), "daily backup failed");
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "could not start the daily backup");
    }
}

/// A manual backup under the global write lock; `busy` while a write job runs.
pub(crate) async fn create_manual(state: &State<'_, AppState>) -> Result<BackupInfo, ApiError> {
    let db = std::sync::Arc::clone(&state.db);
    let jobs = state.jobs.clone();
    let dir = state.backup_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let policy = policy_for(&dir)?;
        jobs.try_exclusive(|| write_backup(&db, &dir, &policy, Tag::Manual))
            .transpose()
    })
    .await
    .map_err(join_error)?
    .map_err(|e| {
        tracing::error!(error = %format!("{e:#}"), "manual backup failed");
        ApiError::internal("backup failed")
    })?
    .ok_or_else(|| {
        ApiError::new(
            ErrorCode::Busy,
            "A background task is changing the library.",
        )
    })
}

/// Validates a name from the webview and returns the guarded path of that existing backup.
fn resolve(dir: &Path, id: &str) -> Result<(cf_scan::GuardedPath, Parsed), ApiError> {
    let parsed = parse_name(id)
        .ok_or_else(|| ApiError::new(ErrorCode::InvalidInput, "Not a backup name."))?;
    let not_found = || ApiError::new(ErrorCode::NotFound, "The backup no longer exists.");
    let policy = policy_for(dir).map_err(|_| not_found())?;
    let path = policy.check(dir.join(id)).map_err(|_| not_found())?;
    if !std::fs::metadata(path.as_path()).is_ok_and(|m| m.is_file()) {
        return Err(not_found());
    }
    Ok((path, parsed))
}

/// The most a restored backup may expand to: 4 x the current library, within the floor/ceiling.
fn restore_cap(db: &Db) -> u64 {
    let bytes = db
        .read(|c| {
            let pages: i64 = c.query_row("PRAGMA page_count", [], |r| r.get(0))?;
            let size: i64 = c.query_row("PRAGMA page_size", [], |r| r.get(0))?;
            Ok(u64::try_from(pages.saturating_mul(size)).unwrap_or(0))
        })
        .unwrap_or(0);
    bytes
        .saturating_mul(4)
        .clamp(RESTORE_FLOOR, RESTORE_CEILING)
}

/// Copies/decompresses the backup into a temp file in the backups folder (size-capped), checking
/// for cancellation as it goes. The temp file is removed on every error path.
fn extract(
    ctx: &cf_jobs::JobCtx,
    dir: &Path,
    src: &Path,
    compressed: bool,
    cap: u64,
) -> Result<TempFile, JobError> {
    let invalid = |e: &dyn std::fmt::Display| {
        tracing::info!(error = %e, "backup could not be read");
        JobError::failed("errors.backup_invalid", e)
    };
    let policy = policy_for(dir).map_err(|e| invalid(&format!("{e:#}")))?;
    let target = policy
        .check_new(dir.join(temp_name("restore")))
        .map_err(|e| invalid(&e))?;
    let mut out = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target.as_path())
        .map_err(|e| invalid(&e))?;
    let temp = TempFile(target.as_path().to_path_buf());
    let mut file = std::fs::File::open(src).map_err(|e| invalid(&e))?;
    if compressed {
        // A frame that declares its size is refused before a byte is decompressed.
        let mut head = [0_u8; 18];
        let n = file.read(&mut head).map_err(|e| invalid(&e))?;
        if let Ok(Some(declared)) = zstd::zstd_safe::get_frame_content_size(&head[..n])
            && declared > cap
        {
            return Err(invalid(&"backup is larger than the restore limit"));
        }
        std::io::Seek::rewind(&mut file).map_err(|e| invalid(&e))?;
    }
    let reader: Box<dyn std::io::Read> = if compressed {
        Box::new(zstd::stream::read::Decoder::new(file).map_err(|e| invalid(&e))?)
    } else {
        Box::new(std::io::BufReader::new(file))
    };
    let mut limited = reader.take(cap + 1);
    let mut buf = vec![0_u8; CHUNK];
    let mut copied: u64 = 0;
    loop {
        ctx.checkpoint()?;
        let n = limited.read(&mut buf).map_err(|e| invalid(&e))?;
        if n == 0 {
            break;
        }
        copied += n as u64;
        if copied > cap {
            return Err(invalid(&"backup is larger than the restore limit"));
        }
        out.write_all(&buf[..n]).map_err(|e| invalid(&e))?;
    }
    out.sync_all().map_err(|e| invalid(&e))?;
    Ok(temp)
}

/// Every backup, newest first.
#[tauri::command]
#[specta::specta]
pub(crate) async fn backups_list(state: State<'_, AppState>) -> Result<Vec<BackupInfo>, ApiError> {
    let dir = state.backup_dir.clone();
    tauri::async_runtime::spawn_blocking(move || list_in(&dir))
        .await
        .map_err(join_error)
}

/// Takes a manual backup now.
#[tauri::command]
#[specta::specta]
pub(crate) async fn backups_create(state: State<'_, AppState>) -> Result<BackupInfo, ApiError> {
    create_manual(&state).await
}

/// Restores the library from a backup as a write job (the current library is snapshotted first,
/// so a restore can itself be undone by restoring that snapshot). Returns the job id.
#[tauri::command]
#[specta::specta]
pub(crate) async fn backups_restore(
    state: State<'_, AppState>,
    id: String,
) -> Result<u32, ApiError> {
    let dir = state.backup_dir.clone();
    // Only the name is checked here; reading, decompressing and validating the backup happens in
    // the job, under the write lock, where it can be cancelled.
    let (src, compressed) = tauri::async_runtime::spawn_blocking(move || {
        resolve(&dir, &id).map(|(path, parsed)| (path.as_path().to_path_buf(), parsed.compressed))
    })
    .await
    .map_err(join_error)??;
    let dir = state.backup_dir.clone();
    let db = std::sync::Arc::clone(&state.db);
    // Results computed from the library being replaced; the DJ-app sync state describes files
    // outside the library and stays.
    let fix_scan = std::sync::Arc::clone(&state.fix_scan);
    let dupe_scan = std::sync::Arc::clone(&state.dupe_scan);
    let relocate_plan = std::sync::Arc::clone(&state.relocate_plan);
    state
        .jobs
        .spawn(
            JobKind::Backup,
            JobMode::Write,
            "jobs.restoreBackup",
            move |ctx| {
                let cap = restore_cap(&db);
                // `temp` is removed when this closure ends, on every path.
                let temp = extract(ctx, &dir, &src, compressed, cap)?;
                match Db::validate_backup(temp.path()) {
                    Ok(_) => {}
                    Err(cf_db::DbError::TooNew { found, supported }) => {
                        return Err(JobError::failed(
                            "errors.backup_too_new",
                            format!("schema {found} > {supported}"),
                        ));
                    }
                    Err(cf_db::DbError::Corrupt) => {
                        return Err(JobError::failed("errors.backup_invalid", "damaged backup"));
                    }
                    Err(other) => return Err(JobError::failed("errors.restore_failed", other)),
                }
                ctx.checkpoint()?;
                db.restore_from(temp.path()).map_err(|e| match e {
                    cf_db::DbError::Cancelled => JobError::Cancelled,
                    other => JobError::failed("errors.restore_failed", other),
                })?;
                *fix_scan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    crate::fixes::FixScan::default();
                *dupe_scan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) =
                    crate::dupes::DupeScan::default();
                relocate_plan
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clear();
                Ok(())
            },
        )
        .map_err(|e| ApiError::internal(format!("could not start the job: {e}")))
}

/// Deletes a manual backup; automatic ones are managed by the retention policy.
#[tauri::command]
#[specta::specta]
pub(crate) async fn backups_delete(state: State<'_, AppState>, id: String) -> Result<(), ApiError> {
    let dir = state.backup_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (path, parsed) = resolve(&dir, &id)?;
        if parsed.kind != BackupKind::Manual || path.is_root() {
            return Err(ApiError::new(
                ErrorCode::InvalidInput,
                "Only manual backups can be deleted.",
            ));
        }
        std::fs::remove_file(path.as_path()).map_err(|e| {
            tracing::warn!(error = %e, "backup could not be deleted");
            ApiError::internal("delete failed")
        })
    })
    .await
    .map_err(join_error)?
}

/// Shows a backup (or, without `id`, the backups folder) in Finder / Explorer.
#[tauri::command]
#[specta::specta]
pub(crate) async fn backups_reveal(
    state: State<'_, AppState>,
    id: Option<String>,
) -> Result<(), ApiError> {
    let dir = state.backup_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let path = match id {
            Some(id) => resolve(&dir, &id)?.0.as_path().to_path_buf(),
            None => dir,
        };
        tauri_plugin_opener::reveal_item_in_dir(&path).map_err(|e| {
            tracing::info!(error = %e, "reveal failed");
            ApiError::new(ErrorCode::NotFound, "The backup can't be shown.")
        })
    })
    .await
    .map_err(join_error)?
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn names_parse_exactly() {
        let p = parse_name("1700000000000-job12.db.zst").unwrap();
        assert_eq!(
            (p.ts, p.kind, p.compressed),
            (1_700_000_000_000, BackupKind::BeforeChange, true)
        );
        assert_eq!(parse_name("5-daily.db").unwrap().kind, BackupKind::Daily);
        assert_eq!(
            parse_name("5-manual.db.zst").unwrap().kind,
            BackupKind::Manual
        );
        for bad in [
            "",
            "..",
            "../5-daily.db",
            "a/5-daily.db",
            "5-daily.db.zst.part",
            "-5-daily.db",
            "5-job.db",
            "5-jobx.db",
            "5-job1x.db",
            "5-weekly.db",
            "x-daily.db",
            "5-daily.DB",
            "5-daily.db ",
            " 5-daily.db",
            "5-daily.db.zst.db",
            "5\\6-daily.db",
            "1234567890123456-daily.db",
        ] {
            assert!(parse_name(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn retention_keeps_newest_and_one_per_week() {
        let now = 100 * WEEK_MS;
        // 30 hourly backups: the 10 older ones are not the newest of their week -> expire.
        let hourly: Vec<i64> = (0..30).map(|i| now - i * 3_600_000).collect();
        assert_eq!(select_expired(&hourly, now).len(), 10);
        // 25 weekly backups: 20 newest kept; the rest are 20+ weeks old (beyond 13) -> expire.
        let weekly: Vec<i64> = (0..25).map(|i| now - i * WEEK_MS).collect();
        assert_eq!(select_expired(&weekly, now).len(), 5);
        // Daily for 25 days: only items past the newest 20 can expire, and a week's newest stays.
        let daily: Vec<i64> = (0..25).map(|i| now - i * DAY_MS).collect();
        assert!(select_expired(&daily, now).iter().all(|&i| i >= 20));
        // Too few to prune.
        assert!(select_expired(&hourly[..20], now).is_empty());
        // 30 weekly backups 13..43 weeks old only: all within the first 20 kept, rest expire.
        let old: Vec<i64> = (0..30).map(|i| now - (13 + i) * WEEK_MS).collect();
        assert_eq!(select_expired(&old, now).len(), 10);
    }
}

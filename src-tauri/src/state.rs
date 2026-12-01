//! Process-wide state: the library database and the job manager.

use std::{path::PathBuf, sync::Arc};

use anyhow::Context as _;
use cf_db::Db;
use cf_jobs::{BeforeWrite, JobError, JobInfo, JobManager};
use cf_scan::{PathPolicy, remap::RemapRule};
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use crate::events::{JobUpdated, PlayerChanged};

/// Backups kept by the automatic pre-write snapshot (E11 replaces this with the full policy).
const KEEP_BACKUPS: usize = 20;

#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) db: Arc<Db>,
    pub(crate) jobs: JobManager,
    /// Folders the user approved for the library (`fs_guard` roots), persisted in `setting`.
    pub(crate) roots: Arc<std::sync::Mutex<PathPolicy>>,
    pub(crate) player: cf_audio::player::Player,
    pub(crate) cache: Arc<crate::cache::Cache>,
    /// Tracks whose overview waveform is being computed (one job per track at a time).
    pub(crate) waveforms_running: Arc<std::sync::Mutex<std::collections::HashSet<i64>>>,
    /// The latest waveform job; starting another cancels it.
    pub(crate) waveform_job: std::sync::Mutex<Option<u32>>,
    /// Drive remap rules (LIB-14), persisted in `setting`; applied whenever a stored path is opened.
    pub(crate) remaps: Arc<std::sync::RwLock<Vec<RemapRule>>>,
    /// The last Relocate scan's proposals, until applied or replaced (LIB-08). Kept here so the
    /// webview only ever sends track ids back, never paths.
    pub(crate) relocate_plan: Arc<std::sync::Mutex<Vec<cf_scan::relocate::Proposal>>>,
    /// The last Smart Fixes scan (FIX-01); reset when a fix is applied.
    pub(crate) fix_scan: crate::fixes::FixScanCell,
    /// Where the automatic backups go (LIB-15 shows the newest one's age).
    pub(crate) backup_dir: PathBuf,
    /// The last Find Duplicates scan (DD-01).
    pub(crate) dupe_scan: crate::dupes::DupeScanCell,
    /// Opened DJ library, chosen export targets and the last export report (E10).
    pub(crate) sync: crate::sync::SyncCell,
}

const ROOTS_KEY: &str = "library_roots";
const REMAP_KEY: &str = "drive_remap";

impl AppState {
    pub(crate) fn init(app: &AppHandle) -> anyhow::Result<Self> {
        let data = app
            .path()
            .app_data_dir()
            .context("resolving app data dir")?;
        // Own subfolder: target DJ-app backups (sync) live elsewhere and are never pruned here.
        let backups = data.join("backups").join("auto");
        std::fs::create_dir_all(&backups).context("creating data dirs")?;

        let db = Arc::new(Db::open(&data.join("library.db")).context("opening library database")?);
        // "Recently deleted" keeps lists for 30 days (PL-01); older ones go now.
        if let Err(e) = db.purge_deleted(Some(
            cf_core::time::now_ms() - cf_db::playlists::KEEP_DELETED_MS,
        )) {
            tracing::warn!(error = %e, "failed to purge old deleted lists");
        }
        let mut policy = PathPolicy::new();
        policy
            .add_root(&backups)
            .context("approving backup folder")?;

        let jobs = JobManager::new(
            Arc::new(Emitter(app.clone())),
            Some(Arc::new(AutoBackup {
                db: Arc::clone(&db),
                dir: backups.clone(),
                policy,
            })),
        );
        let roots = Arc::new(std::sync::Mutex::new(load_roots(&db)));
        let remaps = Arc::new(std::sync::RwLock::new(load_remaps(&db)));
        let player = cf_audio::player::Player::spawn(Arc::new(Emitter(app.clone())))
            .context("starting the audio player")?;
        let cache_dir = app
            .path()
            .app_cache_dir()
            .context("resolving app cache dir")?;
        let cache = Arc::new(crate::cache::Cache::new(cache_dir)?);
        Ok(Self {
            db,
            jobs,
            roots,
            player,
            cache,
            waveforms_running: Arc::default(),
            waveform_job: std::sync::Mutex::default(),
            remaps,
            relocate_plan: Arc::default(),
            fix_scan: Arc::default(),
            backup_dir: backups,
            dupe_scan: Arc::default(),
            sync: Arc::default(),
        })
    }

    /// A `'static` handle for opening track files off the IPC thread.
    pub(crate) fn files(&self) -> TrackFiles {
        TrackFiles {
            db: Arc::clone(&self.db),
            roots: Arc::clone(&self.roots),
            remaps: Arc::clone(&self.remaps),
        }
    }
}

/// Opens library files through `fs_guard`; cheap to clone into blocking tasks.
#[derive(Debug, Clone)]
pub(crate) struct TrackFiles {
    db: Arc<Db>,
    roots: Arc<std::sync::Mutex<PathPolicy>>,
    remaps: Arc<std::sync::RwLock<Vec<RemapRule>>>,
}

impl TrackFiles {
    /// A library track's file path, checked through `fs_guard` and required to be a regular file
    /// (opening a FIFO or device would block a worker forever).
    pub(crate) fn path(
        &self,
        id: i64,
    ) -> Result<(std::path::PathBuf, cf_db::library::TrackFile), cf_core::ApiError> {
        use cf_core::{ApiError, ErrorCode};
        let track = self
            .db
            .track_file(id)
            .map_err(|e| ApiError::internal(e.to_string()))?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "Track not found."))?;
        let path = cf_scan::remap::apply(
            &self
                .remaps
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            &track.path,
        )
        .into_owned();
        let guarded = self
            .roots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .check(&path)
            .map_err(|e| {
                // Gone (unplugged drive, moved file) or no longer inside an approved folder.
                tracing::info!(error = %e, "track file not available");
                ApiError::new(ErrorCode::NotFound, "The file is missing.")
            })?;
        let regular = std::fs::metadata(guarded.as_path()).is_ok_and(|m| m.file_type().is_file());
        if !regular {
            return Err(ApiError::new(ErrorCode::NotFound, "The file is missing."));
        }
        Ok((guarded.as_path().to_path_buf(), track))
    }

    /// Opens a library track's file for reading, through `fs_guard` (SECURITY.md §2).
    pub(crate) fn open(
        &self,
        id: i64,
    ) -> Result<(std::fs::File, cf_db::library::TrackFile), cf_core::ApiError> {
        let (path, track) = self.path(id)?;
        let file = std::fs::File::open(&path).map_err(|e| {
            tracing::info!(error = %e, "track file could not be opened");
            cf_core::ApiError::new(cf_core::ErrorCode::NotFound, "The file is missing.")
        })?;
        Ok((file, track))
    }
}

impl AppState {
    /// Approves `folder` as a library root and adds it to the saved list. Saved roots that are
    /// unavailable right now (unplugged drive) stay saved.
    pub(crate) fn approve_root(&self, folder: &std::path::Path) -> anyhow::Result<()> {
        let mut roots = self
            .roots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        roots.add_root(folder).context("approving folder")?;
        // Saved as chosen (not canonical): stored track paths are prefix-free (`C:/…`), and
        // `fs_guard`'s lexical containment test compares them with this form.
        let chosen = cf_scan::walk::strip_verbatim(folder.to_str().context("folder is not UTF-8")?)
            .into_owned();
        let mut list = saved_list::<String>(&self.db, ROOTS_KEY);
        if !list.iter().any(|r| r == &chosen) {
            list.push(chosen);
        }
        save_setting(&self.db, ROOTS_KEY, &list)
    }

    /// Replaces the drive remap rules and persists them.
    pub(crate) fn set_remaps(&self, rules: Vec<RemapRule>) -> anyhow::Result<()> {
        let pairs: Vec<(&str, &str)> = rules
            .iter()
            .map(|r| (r.from.as_str(), r.to.as_str()))
            .collect();
        save_setting(&self.db, REMAP_KEY, &pairs)?;
        *self
            .remaps
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = rules;
        Ok(())
    }
}

pub(crate) fn saved_list<T: serde::de::DeserializeOwned>(db: &Db, key: &str) -> Vec<T> {
    db.read(|c| {
        Ok(
            c.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
                r.get::<_, String>(0)
            })
            .ok(),
        )
    })
    .ok()
    .flatten()
    .and_then(|s| serde_json::from_str(&s).ok())
    .unwrap_or_default()
}

pub(crate) fn save_setting(
    db: &Db,
    key: &str,
    value: &impl serde::Serialize,
) -> anyhow::Result<()> {
    let json = serde_json::to_string(value)?;
    db.write(|tx| {
        tx.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, json.as_str()],
        )?;
        Ok(())
    })?;
    Ok(())
}

/// Re-approves saved roots that became available since startup (a drive was plugged in). Resolving
/// them can wait on a sleeping disk or an offline share, so call it from a job thread: the lock is
/// held only for the in-memory merge.
pub(crate) fn refresh_roots(db: &Db, roots: &std::sync::Mutex<PathPolicy>) {
    let mut found = PathPolicy::new();
    for root in saved_list::<String>(db, ROOTS_KEY) {
        let _ = found.add_root(cf_scan::walk::strip_verbatim(&root).as_ref());
    }
    roots
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .merge(&found);
}

/// Saved remap rules; malformed entries are dropped.
fn load_remaps(db: &Db) -> Vec<RemapRule> {
    saved_list::<(String, String)>(db, REMAP_KEY)
        .into_iter()
        .filter_map(|(from, to)| {
            Some(RemapRule {
                from: cf_scan::remap::normalize(&from)?,
                to: cf_scan::remap::normalize(&to)?,
            })
        })
        .collect()
}

impl AppState {}

/// Re-approves saved roots; folders that no longer exist are skipped (they stay in the setting
/// until the user removes them, so an unplugged drive doesn't lose its approval).
fn load_roots(db: &Db) -> PathPolicy {
    let mut policy = PathPolicy::new();
    for root in saved_list::<String>(db, ROOTS_KEY) {
        if let Err(e) = policy.add_root(cf_scan::walk::strip_verbatim(&root).as_ref()) {
            tracing::info!(error = %e, "saved library folder unavailable");
        }
    }
    policy
}

/// Forwards job updates to the webview as a typed event.
struct Emitter(AppHandle);

impl cf_jobs::JobEvents for Emitter {
    fn updated(&self, job: &JobInfo) {
        if let Err(e) = JobUpdated(job.clone()).emit(&self.0) {
            tracing::warn!(error = %e, "failed to emit job update");
        }
    }
}

impl cf_audio::player::PlayerEvents for Emitter {
    fn changed(&self, status: &cf_audio::player::PlayerStatus) {
        if let Err(e) = PlayerChanged(status.clone()).emit(&self.0) {
            tracing::warn!(error = %e, "failed to emit player update");
        }
    }
}

/// SYS-01 minimum: snapshot the library before every write job, keep the newest few.
struct AutoBackup {
    db: Arc<Db>,
    dir: PathBuf,
    policy: PathPolicy,
}

impl BeforeWrite for AutoBackup {
    fn before_write(&self, job: &JobInfo) -> Result<(), JobError> {
        let name = format!("{}-job{}.db", cf_core::time::now_ms(), job.id);
        let target = self
            .policy
            .check_new(self.dir.join(name))
            .map_err(|e| JobError::failed("errors.backup_failed", e))?;
        self.db
            .backup_to(target.as_path())
            .map_err(|e| JobError::failed("errors.backup_failed", e))?;
        self.prune(target.as_path());
        Ok(())
    }
}

impl AutoBackup {
    /// Keeps the newest `KEEP_BACKUPS` auto-backups. Only files named `<ms>-job<id>.db` count,
    /// ordered by their parsed timestamp; `just_written` is never deleted.
    fn prune(&self, just_written: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut backups: Vec<(i64, PathBuf)> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter_map(|p| auto_backup_ts(&p).map(|ts| (ts, p)))
            .collect();
        backups.sort_unstable_by_key(|(ts, _)| std::cmp::Reverse(*ts));
        for (_, old) in backups.into_iter().skip(KEEP_BACKUPS) {
            if old == just_written {
                continue;
            }
            if let Ok(guarded) = self.policy.check(&old)
                && !guarded.is_root()
                && let Err(e) = std::fs::remove_file(guarded.as_path())
            {
                tracing::warn!(error = %e, "failed to prune old backup");
            }
        }
    }
}

/// Timestamp of the newest auto-backup in `dir`, if any.
pub(crate) fn last_auto_backup(dir: &std::path::Path) -> Option<i64> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| auto_backup_ts(&e.path()))
        .max()
}

/// Parses `<ms>-job<id>.db`; anything else is not ours to prune.
fn auto_backup_ts(path: &std::path::Path) -> Option<i64> {
    let name = path.file_name()?.to_str()?;
    let (ts, rest) = name.split_once("-job")?;
    let id = rest.strip_suffix(".db")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(ts) && digits(id))
        .then(|| ts.parse().ok())
        .flatten()
}

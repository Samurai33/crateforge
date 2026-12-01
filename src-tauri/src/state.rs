//! Process-wide state: the library database and the job manager.

use std::{path::PathBuf, sync::Arc};

use anyhow::Context as _;
use cf_db::Db;
use cf_jobs::{BeforeWrite, JobError, JobInfo, JobManager};
use cf_scan::PathPolicy;
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use crate::events::JobUpdated;

/// Backups kept by the automatic pre-write snapshot (E11 replaces this with the full policy).
const KEEP_BACKUPS: usize = 20;

#[derive(Debug)]
pub(crate) struct AppState {
    pub(crate) db: Arc<Db>,
    pub(crate) jobs: JobManager,
    /// Folders the user approved for the library (`fs_guard` roots), persisted in `setting`.
    pub(crate) roots: std::sync::Mutex<PathPolicy>,
}

const ROOTS_KEY: &str = "library_roots";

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
        let mut policy = PathPolicy::new();
        policy
            .add_root(&backups)
            .context("approving backup folder")?;

        let jobs = JobManager::new(
            Arc::new(Emitter(app.clone())),
            Some(Arc::new(AutoBackup {
                db: Arc::clone(&db),
                dir: backups,
                policy,
            })),
        );
        let roots = std::sync::Mutex::new(load_roots(&db));
        Ok(Self { db, jobs, roots })
    }

    /// Approves `folder` as a library root and persists the list.
    pub(crate) fn approve_root(&self, folder: &std::path::Path) -> anyhow::Result<()> {
        let mut roots = self
            .roots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        roots.add_root(folder).context("approving folder")?;
        let list: Vec<String> = roots
            .roots()
            .filter_map(|p| p.to_str().map(str::to_owned))
            .collect();
        let json = serde_json::to_string(&list)?;
        self.db.write(|tx| {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [ROOTS_KEY, json.as_str()],
            )?;
            Ok(())
        })?;
        Ok(())
    }
}

/// Re-approves saved roots; folders that no longer exist are skipped (they stay in the setting
/// until the user removes them, so an unplugged drive doesn't lose its approval).
fn load_roots(db: &Db) -> PathPolicy {
    let mut policy = PathPolicy::new();
    let saved: Option<String> = db
        .read(|c| {
            Ok(c.query_row(
                "SELECT value FROM setting WHERE key = ?1",
                [ROOTS_KEY],
                |r| r.get(0),
            )
            .ok())
        })
        .ok()
        .flatten();
    let list: Vec<String> = saved
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    for root in list {
        if let Err(e) = policy.add_root(&root) {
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

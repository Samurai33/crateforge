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
}

impl AppState {
    pub(crate) fn init(app: &AppHandle) -> anyhow::Result<Self> {
        let data = app
            .path()
            .app_data_dir()
            .context("resolving app data dir")?;
        let backups = data.join("backups");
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
        Ok(Self { db, jobs })
    }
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
        self.prune();
        Ok(())
    }
}

impl AutoBackup {
    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "db"))
            .collect();
        // Names start with a millisecond timestamp, so lexical order is chronological.
        files.sort_unstable();
        let excess = files.len().saturating_sub(KEEP_BACKUPS);
        for old in files.into_iter().take(excess) {
            if let Ok(guarded) = self.policy.check(&old)
                && !guarded.is_root()
                && let Err(e) = std::fs::remove_file(guarded.as_path())
            {
                tracing::warn!(error = %e, "failed to prune old backup");
            }
        }
    }
}

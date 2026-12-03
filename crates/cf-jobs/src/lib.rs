//! Background jobs (ARCHITECTURE.md §4): anything that takes more than ~100 ms.
//!
//! Each job runs on its own OS thread (jobs are blocking IO/CPU work; no async runtime needed).
//! **Write** jobs are serialized by one global lock and run the [`BeforeWrite`] hook first
//! (automatic backup, SYS-01); **read** jobs run concurrently. Progress is throttled to 10 Hz
//! and delivered through [`JobEvents`], which the app forwards to the UI.
#![forbid(unsafe_code)]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use serde::Serialize;
use specta::Type;

/// Minimum time between two progress events of the same job.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// Finished jobs kept for the job tray.
const KEEP_FINISHED: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Import,
    ScanFolder,
    Analyze,
    FindDupes,
    SmartFix,
    Sync,
    LookupTags,
    FileOps,
    Backup,
}

/// Whether the job mutates the library (serialized, backed up first) or only reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobMode {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    /// Waiting for the write lock.
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// Snapshot of a job, sent to the UI.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobInfo {
    pub id: u32,
    pub kind: JobKind,
    /// i18n key describing the job (e.g. `jobs.import`).
    pub label: String,
    pub state: JobState,
    pub done: u32,
    pub total: u32,
    /// i18n key or short detail for the current step.
    pub message: Option<String>,
    /// i18n key of the error when `state == failed`.
    pub error: Option<String>,
}

/// How a job body ends unsuccessfully.
#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error("cancelled")]
    Cancelled,
    /// `key` is an i18n key safe to show; `detail` goes to the log only.
    #[error("{key}")]
    Failed { key: String, detail: String },
}

impl JobError {
    pub fn failed(key: impl Into<String>, detail: impl std::fmt::Display) -> Self {
        Self::Failed {
            key: key.into(),
            detail: detail.to_string(),
        }
    }
}

/// Receives job updates (implemented by the app to emit typed IPC events).
pub trait JobEvents: Send + Sync {
    fn updated(&self, job: &JobInfo);
}

/// Runs before every write job, while holding the write lock (automatic backup, SYS-01).
/// Returning an error fails the job without running it: no backup, no write (SAFE-04).
pub trait BeforeWrite: Send + Sync {
    fn before_write(&self, job: &JobInfo) -> Result<(), JobError>;
}

/// Passed to the job body.
#[derive(Debug)]
pub struct JobCtx {
    shared: Arc<Shared>,
    id: u32,
    cancel: Arc<AtomicBool>,
    last_emit: Mutex<Option<Instant>>,
}

impl JobCtx {
    /// Reports progress (throttled). Cheap enough to call per item.
    pub fn progress(&self, done: u32, total: u32, message: Option<&str>) {
        let mut last = self
            .last_emit
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let due = last.is_none_or(|t| now.duration_since(t) >= PROGRESS_INTERVAL) || done >= total;
        if due {
            *last = Some(now);
            drop(last);
            self.shared.update(self.id, |j| {
                j.done = done;
                j.total = total;
                j.message = message.map(str::to_owned);
            });
        }
    }

    /// Returns `Err(Cancelled)` once the user cancelled; call between items and use `?`.
    pub fn checkpoint(&self) -> Result<(), JobError> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(JobError::Cancelled)
        } else {
            Ok(())
        }
    }
}

struct Entry {
    info: JobInfo,
    cancel: Arc<AtomicBool>,
}

struct Shared {
    jobs: Mutex<HashMap<u32, Entry>>,
    events: Arc<dyn JobEvents>,
    before_write: Option<Arc<dyn BeforeWrite>>,
    write_lock: Mutex<()>,
    next_id: AtomicU32,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared").finish_non_exhaustive()
    }
}

impl Shared {
    fn update(&self, id: u32, f: impl FnOnce(&mut JobInfo)) {
        let snapshot = {
            let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(entry) = jobs.get_mut(&id) else {
                return;
            };
            f(&mut entry.info);
            entry.info.clone()
        };
        self.events.updated(&snapshot);
    }

    fn prune(&self) {
        let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
        let mut finished: Vec<u32> = jobs
            .values()
            .filter(|e| {
                matches!(
                    e.info.state,
                    JobState::Done | JobState::Failed | JobState::Cancelled
                )
            })
            .map(|e| e.info.id)
            .collect();
        if finished.len() > KEEP_FINISHED {
            finished.sort_unstable();
            for id in &finished[..finished.len() - KEEP_FINISHED] {
                jobs.remove(id);
            }
        }
    }
}

/// Owns all background jobs. Clone freely.
#[derive(Clone, Debug)]
pub struct JobManager {
    shared: Arc<Shared>,
}

impl JobManager {
    pub fn new(events: Arc<dyn JobEvents>, before_write: Option<Arc<dyn BeforeWrite>>) -> Self {
        Self {
            shared: Arc::new(Shared {
                jobs: Mutex::new(HashMap::new()),
                events,
                before_write,
                write_lock: Mutex::new(()),
                next_id: AtomicU32::new(1),
            }),
        }
    }

    /// Starts a job; returns its id immediately.
    pub fn spawn<F>(
        &self,
        kind: JobKind,
        mode: JobMode,
        label: &str,
        body: F,
    ) -> std::io::Result<u32>
    where
        F: FnOnce(&JobCtx) -> Result<(), JobError> + Send + 'static,
    {
        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let info = JobInfo {
            id,
            kind,
            label: label.to_owned(),
            state: JobState::Queued,
            done: 0,
            total: 0,
            message: None,
            error: None,
        };
        self.shared
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                id,
                Entry {
                    info: info.clone(),
                    cancel: Arc::clone(&cancel),
                },
            );
        self.shared.events.updated(&info);

        let shared = Arc::clone(&self.shared);
        std::thread::Builder::new()
            .name(format!("job-{id}"))
            .spawn(move || {
                run(&shared, id, mode, &info, cancel, body);
                shared.prune();
            })?;
        Ok(id)
    }

    /// Requests cancellation; the job stops at its next [`JobCtx::checkpoint`].
    pub fn cancel(&self, id: u32) -> bool {
        let jobs = self
            .shared
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        jobs.get(&id).is_some_and(|e| {
            e.cancel.store(true, Ordering::Relaxed);
            true
        })
    }

    /// Runs `f` while holding the global write lock, without blocking: returns `None` if a write
    /// job is running. Used for short synchronous writes such as undo/redo, which must never
    /// interleave with a write job's batches.
    pub fn try_exclusive<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        let guard = match self.shared.write_lock.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return None,
        };
        let out = f();
        drop(guard);
        Some(out)
    }

    /// Like [`Self::try_exclusive`], but runs the [`BeforeWrite`] hook (auto-backup) first, under
    /// the same lock; if the hook fails, `f` never runs. For synchronous writes that are large or
    /// can't be undone (tagging thousands of tracks, deleting tags).
    pub fn try_exclusive_backed<T>(
        &self,
        kind: JobKind,
        label: &str,
        f: impl FnOnce() -> T,
    ) -> Option<Result<T, JobError>> {
        self.try_exclusive(|| {
            if let Some(hook) = &self.shared.before_write {
                let info = JobInfo {
                    id: self.shared.next_id.fetch_add(1, Ordering::Relaxed),
                    kind,
                    label: label.to_owned(),
                    state: JobState::Running,
                    done: 0,
                    total: 0,
                    message: None,
                    error: None,
                };
                hook.before_write(&info)?;
            }
            Ok(f())
        })
    }

    /// Current and recently finished jobs, newest first.
    pub fn list(&self) -> Vec<JobInfo> {
        let jobs = self
            .shared
            .jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut out: Vec<JobInfo> = jobs.values().map(|e| e.info.clone()).collect();
        out.sort_unstable_by_key(|j| std::cmp::Reverse(j.id));
        out
    }
}

fn run<F>(
    shared: &Arc<Shared>,
    id: u32,
    mode: JobMode,
    info: &JobInfo,
    cancel: Arc<AtomicBool>,
    body: F,
) where
    F: FnOnce(&JobCtx) -> Result<(), JobError>,
{
    // Hold the global write lock for the whole job; poisoning only means a previous job panicked.
    let write = (mode == JobMode::Write).then(|| {
        shared
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    });

    let ctx = JobCtx {
        shared: Arc::clone(shared),
        id,
        cancel,
        last_emit: Mutex::new(None),
    };
    // A panicking hook or body (e.g. on a hostile file) must still end as `Failed`, never leave a
    // job stuck as `Running` (SECURITY.md §3).
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ctx.checkpoint().and_then(|()| {
            shared.update(id, |j| j.state = JobState::Running);
            if mode == JobMode::Write
                && let Some(hook) = &shared.before_write
            {
                hook.before_write(info)?;
            }
            body(&ctx)
        })
    }))
    .unwrap_or_else(|_| Err(JobError::failed("errors.internal", "job panicked")));

    // Release the write lock before announcing the end: a caller reacting to `Done`/`Failed`
    // (undo, the next write job) must not find the lock still held and answer `busy`.
    drop(write);
    shared.update(id, |j| match &result {
        Ok(()) => j.state = JobState::Done,
        Err(JobError::Cancelled) => j.state = JobState::Cancelled,
        Err(JobError::Failed { key, detail }) => {
            tracing::warn!(job = id, error = %detail, "job failed");
            j.state = JobState::Failed;
            j.error = Some(key.clone());
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)] // tests (one simulates a panicking job)
mod tests {
    use std::sync::mpsc;

    use super::*;

    struct Sink(Mutex<mpsc::Sender<JobInfo>>);
    impl JobEvents for Sink {
        fn updated(&self, job: &JobInfo) {
            let _ = self.0.lock().unwrap().send(job.clone());
        }
    }
    struct Hook(Mutex<Vec<String>>, bool);
    impl BeforeWrite for Hook {
        fn before_write(&self, job: &JobInfo) -> Result<(), JobError> {
            self.0.lock().unwrap().push(job.label.clone());
            if self.1 {
                Err(JobError::failed("errors.backup_failed", "disk full"))
            } else {
                Ok(())
            }
        }
    }

    fn wait(rx: &mpsc::Receiver<JobInfo>, id: u32) -> JobInfo {
        loop {
            let j = rx.recv_timeout(Duration::from_secs(5)).unwrap();
            if j.id == id
                && matches!(
                    j.state,
                    JobState::Done | JobState::Failed | JobState::Cancelled
                )
            {
                return j;
            }
        }
    }

    #[test]
    fn backup_runs_before_writes_and_failure_blocks_the_write() {
        for fail in [false, true] {
            let (tx, rx) = mpsc::channel();
            let hook = Arc::new(Hook(Mutex::new(Vec::new()), fail));
            let jobs = JobManager::new(Arc::new(Sink(Mutex::new(tx))), Some(hook.clone()));
            let ran = Arc::new(AtomicBool::new(false));
            let flag = Arc::clone(&ran);
            let id = jobs
                .spawn(JobKind::SmartFix, JobMode::Write, "w", move |_| {
                    flag.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap();
            let done = wait(&rx, id);
            assert_eq!(*hook.0.lock().unwrap(), vec!["w".to_owned()]);
            assert_eq!(
                ran.load(Ordering::SeqCst),
                !fail,
                "a failed backup must prevent the write"
            );
            assert_eq!(
                done.state,
                if fail {
                    JobState::Failed
                } else {
                    JobState::Done
                }
            );

            let id = jobs
                .spawn(JobKind::Import, JobMode::Read, "r", |_| Ok(()))
                .unwrap();
            wait(&rx, id);
            assert_eq!(hook.0.lock().unwrap().len(), 1, "read jobs don't back up");
        }
    }

    #[test]
    fn panicking_job_ends_failed_and_frees_the_lock() {
        let (tx, rx) = mpsc::channel();
        let jobs = JobManager::new(Arc::new(Sink(Mutex::new(tx))), None);
        let id = jobs
            .spawn(
                JobKind::Import,
                JobMode::Write,
                "boom",
                |_| -> Result<(), JobError> { std::panic::panic_any("hostile file") },
            )
            .unwrap();
        assert_eq!(wait(&rx, id).state, JobState::Failed);
        assert_eq!(
            jobs.try_exclusive(|| 1),
            Some(1),
            "write lock usable after a panic"
        );
    }

    #[test]
    fn cancel_stops_at_checkpoint() {
        let (tx, rx) = mpsc::channel();
        let jobs = JobManager::new(Arc::new(Sink(Mutex::new(tx))), None);
        let id = jobs
            .spawn(JobKind::Analyze, JobMode::Read, "loop", |ctx| {
                loop {
                    ctx.checkpoint()?;
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
            .unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert!(jobs.cancel(id));
        assert_eq!(wait(&rx, id).state, JobState::Cancelled);
    }
}

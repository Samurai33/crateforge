//! SQLite schema, migrations and repositories (ARCHITECTURE.md §2).
//!
//! One writer connection (behind a mutex: every write is serialized, never concurrent) and a small
//! pool of read-only connections. WAL mode lets readers run while a write is in progress.
#![forbid(unsafe_code)]

pub mod activity;
pub mod bulk;
pub mod checks;
pub mod cleanup;
pub mod details;
pub mod dupes;
pub mod edit;
pub mod files;
pub mod fixes;
pub mod health;
pub mod history;
pub mod import;
pub mod library;
pub mod locks;
mod migrate;
pub mod playlists;
mod pool;
pub mod query;
pub mod recipe;
pub mod reload;
pub mod smart;
pub mod snapshot;
pub mod tags;
pub mod views;

use std::{
    path::Path,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use rusqlite::{Connection, OpenFlags, Transaction};

pub use rusqlite;

/// Errors from the data layer. Messages carry no paths or user data (SECURITY.md §4).
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("database error")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored value is not valid JSON")]
    Json(#[from] serde_json::Error),
    #[error("database schema version {found} is newer than this app supports ({supported})")]
    TooNew { found: i64, supported: i64 },
    #[error("database connection lock poisoned")]
    Poisoned,
    #[error("{0}")]
    Invalid(&'static str),
    /// Undo/redo or a batch write would overwrite something that changed meanwhile.
    #[error("{0}")]
    Conflict(&'static str),
    /// The action moved or deleted files; undoing it is not supported yet (FILE-04).
    #[error("this action can't be undone")]
    NotUndoable,
    /// A backup file is damaged or isn't a CrateForge library (SYS-01 restore).
    #[error("the backup is not a valid library database")]
    Corrupt,
    /// The caller asked to stop (a cancelled job); the transaction was rolled back.
    #[error("cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, DbError>;

/// Number of read-only connections. Reads are short (paged queries), so a handful is plenty.
const READERS: usize = 4;

/// Handle to the library database. Cheap to share behind an `Arc`.
#[derive(Debug)]
pub struct Db {
    writer: Mutex<Connection>,
    readers: pool::Pool,
    /// Bumped after every committed write (and restore); stamps cached query results.
    generation: AtomicU64,
    /// Row count + total duration of the last grid query, reused while scrolling its windows.
    count_cache: Mutex<library::CountCache>,
}

impl Db {
    /// Opens (creating if needed) the database file and migrates it to the latest schema.
    pub fn open(path: &Path) -> Result<Self> {
        let mut writer = Connection::open(path)?;
        configure(&writer, false)?;
        migrate::run(&mut writer, path)?;
        // Fresh planner statistics for the sort indexes (cheap: only stale tables are analyzed).
        optimize(&writer)?;
        let readers = (0..READERS)
            .map(|_| {
                let conn = Connection::open_with_flags(
                    path,
                    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
                )?;
                configure(&conn, true)?;
                Ok(conn)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            writer: Mutex::new(writer),
            readers: pool::Pool::new(readers),
            generation: AtomicU64::new(0),
            count_cache: Mutex::default(),
        })
    }

    /// Refreshes the query planner's statistics (`PRAGMA optimize`). Call it after a big import
    /// or bulk edit so the track grid keeps choosing the sort indexes.
    pub fn optimize(&self) -> Result<()> {
        optimize(&self.lock_writer())
    }

    /// Runs `f` on a read-only connection.
    ///
    /// Never call `read` or `write` from inside `f`: the pool is small and the writer is not
    /// re-entrant, so nesting can deadlock.
    pub fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let conn = self.readers.get()?;
        f(&conn)
    }

    /// Runs `f` inside a write transaction; commits on `Ok`, rolls back on `Err` (or panic).
    /// Never nest `read`/`write` inside `f` (see [`Db::read`]).
    pub fn write<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut conn = self.lock_writer();
        let tx = conn.transaction()?;
        let out = f(&tx)?;
        tx.commit()?;
        self.generation.fetch_add(1, Ordering::SeqCst);
        Ok(out)
    }

    /// Runs `f` inside a write transaction that is always rolled back: a dry run that shows
    /// exactly what an action would change (SAFE-04). Holds the writer for its duration.
    pub fn dry_run<T>(&self, f: impl FnOnce(&Transaction<'_>) -> Result<T>) -> Result<T> {
        let mut conn = self.lock_writer();
        let tx = conn.transaction()?;
        let out = f(&tx);
        tx.rollback()?;
        out
    }

    /// Consistent snapshot of the whole database into `dest` (must not exist). Used by backups
    /// (SYS-01) before every mutating job. The caller validates `dest` through `fs_guard`.
    pub fn backup_to(&self, dest: &Path) -> Result<()> {
        let dest = dest
            .to_str()
            .ok_or(DbError::Invalid("backup path is not UTF-8"))?;
        self.lock_writer().execute("VACUUM INTO ?1", [dest])?;
        Ok(())
    }

    /// True when the library holds at least one track (the daily backup skips an empty library).
    pub fn has_tracks(&self) -> Result<bool> {
        self.read(|c| Ok(c.query_row("SELECT EXISTS(SELECT 1 FROM track)", [], |r| r.get(0))?))
    }

    /// Checks that `file` is a healthy library database this build can restore: it opens
    /// read-only, `PRAGMA integrity_check` says `ok`, it has a schema (`user_version` > 0) and it
    /// is not newer than this build ([`DbError::TooNew`]). Anything else is [`DbError::Corrupt`].
    /// Returns the file's schema version.
    pub fn validate_backup(file: &Path) -> Result<i64> {
        let conn = open_untrusted(file).map_err(|_| DbError::Corrupt)?;
        // A damaged file may fail any statement, not just the check itself.
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| DbError::Corrupt)?;
        let latest = migrate::latest_version();
        if version > latest {
            return Err(DbError::TooNew {
                found: version,
                supported: latest,
            });
        }
        if version < 1 {
            return Err(DbError::Corrupt);
        }
        // A backup is untrusted input: its schema (triggers, views, generated columns) must be
        // exactly what our migrations produce for that version before any query runs on it.
        let expected = migrate::schema_at(version)?.ok_or(DbError::Corrupt)?;
        let found = migrate::schema_rows(&conn).map_err(|_| DbError::Corrupt)?;
        if found != expected {
            return Err(DbError::Corrupt);
        }
        let verdict: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(|_| DbError::Corrupt)?;
        if verdict != "ok" {
            return Err(DbError::Corrupt);
        }
        Ok(version)
    }

    /// Replaces the whole library with the contents of the backup `src` (SYS-01 restore), in
    /// process, through SQLite's online backup API on the writer connection, so the open
    /// connections never see a swapped file. `src` is validated first
    /// ([`Db::validate_backup`]); an older schema is migrated afterwards. Hold the global write
    /// lock around this (a `JobMode::Write` job): it blocks every writer until done.
    pub fn restore_from(&self, src: &Path) -> Result<()> {
        Self::validate_backup(src)?;
        let source = open_untrusted(src)?;
        let mut conn = self.lock_writer();
        {
            let backup = rusqlite::backup::Backup::new(&source, &mut conn)?;
            let done = backup.run_to_completion(256, std::time::Duration::ZERO, None);
            self.generation.fetch_add(1, Ordering::SeqCst);
            done?;
        }
        // The page-for-page copy carries the source's journal mode; ours is WAL.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        let path = conn
            .path()
            .map(std::path::PathBuf::from)
            .ok_or(DbError::Invalid("library path unavailable"))?;
        migrate::run(&mut conn, &path)?;
        self.generation.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn lock_writer(&self) -> MutexGuard<'_, Connection> {
        // A panic inside a write closure poisons the mutex, but its transaction was rolled back
        // on drop, so the connection is consistent and safe to keep using.
        self.writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Opens a file we didn't write read-only with a hardened connection: untrusted schema objects
/// can't run functions and the defensive flag blocks writes to shadow tables.
fn open_untrusted(file: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch("PRAGMA trusted_schema = OFF;")?;
    conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    Ok(conn)
}

fn optimize(conn: &Connection) -> Result<()> {
    // A bounded sample keeps this fast on 100k+ tracks.
    conn.execute_batch("PRAGMA analysis_limit = 1000; PRAGMA optimize;")?;
    Ok(())
}

fn configure(conn: &Connection, read_only: bool) -> Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         PRAGMA mmap_size = 268435456;
         PRAGMA cache_size = -64000;",
    )?;
    crate::smart::register_regexp(conn)?;
    crate::library::register_id_set(conn)?;
    if read_only {
        conn.execute_batch("PRAGMA query_only = ON;")?;
    } else {
        // WAL is persistent in the file; only the writer needs to set it.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod backup_tests {
    use super::*;

    #[test]
    fn backup_schema_must_match_our_migrations() {
        let dir = std::env::temp_dir().join(format!("cf-db-bk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lib = dir.join("lib.db");
        let snap = dir.join("snap.db");
        let evil = dir.join("evil.db");
        let db = Db::open(&lib).unwrap();
        db.backup_to(&snap).unwrap();
        assert_eq!(
            Db::validate_backup(&snap).unwrap(),
            migrate::latest_version()
        );

        std::fs::copy(&snap, &evil).unwrap();
        let c = Connection::open(&evil).unwrap();
        c.execute_batch("CREATE TRIGGER evil AFTER INSERT ON track BEGIN SELECT 1; END;")
            .unwrap();
        drop(c);
        assert!(matches!(Db::validate_backup(&evil), Err(DbError::Corrupt)));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

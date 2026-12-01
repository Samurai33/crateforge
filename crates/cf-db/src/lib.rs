//! SQLite schema, migrations and repositories (ARCHITECTURE.md §2).
//!
//! One writer connection (behind a mutex: every write is serialized, never concurrent) and a small
//! pool of read-only connections. WAL mode lets readers run while a write is in progress.
#![forbid(unsafe_code)]

pub mod activity;
pub mod bulk;
pub mod cleanup;
pub mod dupes;
pub mod edit;
pub mod files;
pub mod fixes;
pub mod health;
pub mod history;
pub mod import;
pub mod library;
mod migrate;
pub mod playlists;
mod pool;
pub mod query;
pub mod recipe;
pub mod smart;
pub mod snapshot;
pub mod tags;
pub mod views;

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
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
}

impl Db {
    /// Opens (creating if needed) the database file and migrates it to the latest schema.
    pub fn open(path: &Path) -> Result<Self> {
        let mut writer = Connection::open(path)?;
        configure(&writer, false)?;
        migrate::run(&mut writer, path)?;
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
        })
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

    fn lock_writer(&self) -> MutexGuard<'_, Connection> {
        // A panic inside a write closure poisons the mutex, but its transaction was rolled back
        // on drop, so the connection is consistent and safe to keep using.
        self.writer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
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
    if read_only {
        conn.execute_batch("PRAGMA query_only = ON;")?;
    } else {
        // WAL is persistent in the file; only the writer needs to set it.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    }
    Ok(())
}

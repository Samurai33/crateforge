//! Forward-only migrations tracked by `PRAGMA user_version`.
//!
//! We don't use `refinery`: it pins its own `rusqlite`, and two bundled SQLite builds cannot link
//! into one binary (`links = "sqlite3"`). Each migration runs in its own transaction.

use rusqlite::Connection;

use crate::{DbError, Result};

/// Ordered migrations; index + 1 is the schema version. Append only — never edit a shipped one.
const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_init.sql")];

pub(crate) fn run(conn: &mut Connection) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let latest =
        i64::try_from(MIGRATIONS.len()).map_err(|_| DbError::Invalid("too many migrations"))?;
    if current > latest {
        return Err(DbError::TooNew {
            found: current,
            supported: latest,
        });
    }
    for (version, sql) in (current + 1..).zip(
        MIGRATIONS
            .iter()
            .skip(usize::try_from(current).unwrap_or(0)),
    ) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        // PRAGMA can't take bound parameters; `version` is our own integer, not user input.
        tx.execute_batch(&format!("PRAGMA user_version = {version}"))?;
        tx.commit()?;
    }
    Ok(())
}

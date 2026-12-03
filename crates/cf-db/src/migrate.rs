//! Forward-only migrations tracked by `PRAGMA user_version`.
//!
//! We don't use `refinery`: it pins its own `rusqlite`, and two bundled SQLite builds cannot link
//! into one binary (`links = "sqlite3"`). Each migration runs in its own transaction.

use std::path::Path;

use rusqlite::Connection;

use crate::{DbError, Result};

/// Ordered migrations; index + 1 is the schema version. Append only — never edit a shipped one.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_path_lc_trigger.sql"),
    include_str!("../migrations/0003_strip_verbatim_paths.sql"),
    include_str!("../migrations/0004_fix_ignore.sql"),
    include_str!("../migrations/0005_dupes_archive.sql"),
    include_str!("../migrations/0006_track_encoder.sql"),
    include_str!("../migrations/0007_library_depth.sql"),
    include_str!("../migrations/0008_sort_indexes.sql"),
    include_str!("../migrations/0009_fts_prefix.sql"),
    include_str!("../migrations/0010_filter_index.sql"),
];

/// The schema version this build writes (`PRAGMA user_version` of a fully migrated library).
pub(crate) fn latest_version() -> i64 {
    i64::try_from(MIGRATIONS.len()).unwrap_or(i64::MAX)
}

/// One `sqlite_schema` row: (type, name, `tbl_name`, sql with whitespace collapsed).
pub(crate) type SchemaRow = (String, String, String, String);

/// The schema of `conn`, ordered, without SQLite's internal `sqlite_*` tables (stat, sequence...).
pub(crate) fn schema_rows(conn: &Connection) -> Result<Vec<SchemaRow>> {
    let mut stmt = conn.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema
         WHERE substr(name, 1, 7) <> 'sqlite_'
         ORDER BY type, name, tbl_name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let sql: Option<String> = r.get(3)?;
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                sql.unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// The schema our own migrations produce at `version`, built in memory. `None` for a version we
/// never shipped.
pub(crate) fn schema_at(version: i64) -> Result<Option<Vec<SchemaRow>>> {
    let Ok(n) = usize::try_from(version) else {
        return Ok(None);
    };
    if n == 0 || n > MIGRATIONS.len() {
        return Ok(None);
    }
    let conn = Connection::open_in_memory()?;
    for sql in &MIGRATIONS[..n] {
        conn.execute_batch(sql)?;
    }
    schema_rows(&conn).map(Some)
}

/// Migrates to the latest version. An existing library is snapshotted first
/// (`<db>.pre-v<N>.bak`), because a migration is a write to user data (SAFE-04).
pub(crate) fn run(conn: &mut Connection, db_path: &Path) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let latest =
        i64::try_from(MIGRATIONS.len()).map_err(|_| DbError::Invalid("too many migrations"))?;
    if current > latest {
        return Err(DbError::TooNew {
            found: current,
            supported: latest,
        });
    }
    if current > 0 && current < latest {
        let backup = db_path.with_extension(format!("pre-v{latest}.bak"));
        if !backup.exists() {
            let dest = backup
                .to_str()
                .ok_or(DbError::Invalid("backup path is not UTF-8"))?;
            conn.execute("VACUUM INTO ?1", [dest])?;
        }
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

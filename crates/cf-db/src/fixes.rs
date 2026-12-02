//! Storage side of Smart Fixes (FIX-01/07): the fields fixes read, the per-track "ignore this fix"
//! list, and applying chosen values as one undoable action. The fixes themselves are pure
//! functions in `cf-tags`; this crate never interprets them.

use rusqlite::params;

use crate::{
    Db, DbError, Result,
    edit::{EditField, MAX_EDIT_TRACKS, parse_value},
    history::{Batch, FieldSource, LockPolicy, Written},
};

pub const FIX_LABEL: &str = "history.smartFix";

/// Result of [`Db::apply_fix_values`].
#[derive(Debug, Clone, Copy, Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FixApplied {
    /// Values written.
    pub changes: u32,
    /// Values skipped because their field is locked (SAFE-08).
    pub locked_skipped: u32,
}

/// The fields a fix reads, for one track.
#[derive(Debug, Clone, Default)]
pub struct FixSource {
    pub id: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub remixer: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub label: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub grouping: Option<String>,
    pub comment: Option<String>,
    pub year: Option<i64>,
    pub bpm: Option<f64>,
    pub mix: Option<String>,
    pub release_date: Option<String>,
    pub path: String,
}

/// One value to write: `(track, field, new text or None to clear)`.
pub type FixValue = (i64, EditField, Option<String>);

impl Db {
    /// Every track's fix fields (`ids = None`), or only the given tracks.
    pub fn fix_sources(&self, ids: Option<&[i64]>) -> Result<Vec<FixSource>> {
        let filter = ids.map(serde_json::to_string).transpose()?;
        self.read(|conn| {
            let sql = format!(
                "SELECT id, title, artist, remixer, album, album_artist, label, genre, composer,
                        grouping, comment, year, bpm, path, mix, release_date
                 FROM track {} ORDER BY id",
                if filter.is_some() {
                    "WHERE id IN (SELECT value FROM json_each(?1))"
                } else {
                    ""
                }
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let map = |r: &rusqlite::Row<'_>| {
                Ok(FixSource {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    remixer: r.get(3)?,
                    album: r.get(4)?,
                    album_artist: r.get(5)?,
                    label: r.get(6)?,
                    genre: r.get(7)?,
                    composer: r.get(8)?,
                    grouping: r.get(9)?,
                    comment: r.get(10)?,
                    year: r.get(11)?,
                    bpm: r.get(12)?,
                    path: r.get(13)?,
                    mix: r.get(14)?,
                    release_date: r.get(15)?,
                })
            };
            let rows = match &filter {
                Some(json) => stmt
                    .query_map([json], map)?
                    .collect::<std::result::Result<Vec<_>, _>>(),
                None => stmt
                    .query_map([], map)?
                    .collect::<std::result::Result<Vec<_>, _>>(),
            };
            rows.map_err(Into::into)
        })
    }

    /// `(track, fix id)` pairs the user chose to ignore.
    pub fn fix_ignores(&self) -> Result<Vec<(i64, String)>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached("SELECT track_id, fix FROM fix_ignore")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Ignores (or stops ignoring) `fix` for the given tracks. `fix` is a fix id from the closed
    /// set in `cf-tags` (checked by the caller); it is only ever bound, never interpolated.
    pub fn set_fix_ignored(&self, fix: &str, ids: &[i64], ignored: bool) -> Result<usize> {
        if ids.len() > MAX_EDIT_TRACKS || fix.len() > 64 {
            return Err(DbError::Invalid("too many tracks"));
        }
        let json = serde_json::to_string(ids)?;
        self.write(|tx| {
            let n = if ignored {
                tx.execute(
                    "INSERT OR IGNORE INTO fix_ignore (track_id, fix)
                     SELECT value, ?2 FROM json_each(?1) WHERE value IN (SELECT id FROM track)",
                    params![json, fix],
                )?
            } else {
                tx.execute(
                    "DELETE FROM fix_ignore WHERE fix = ?2 AND track_id IN (SELECT value FROM json_each(?1))",
                    params![json, fix],
                )?
            };
            Ok(n)
        })
    }

    /// Forgets every "ignore" of `fix` (the "reset" in the Quick Fixes list).
    pub fn clear_fix_ignores(&self, fix: &str) -> Result<usize> {
        self.write(|tx| Ok(tx.execute("DELETE FROM fix_ignore WHERE fix = ?1", [fix])?))
    }

    /// Writes the chosen values as one undoable action (values parsed and cleaned like a manual
    /// edit). `cancelled` is polled every 1,024 values; returns how many values changed.
    pub fn apply_fix_values(
        &self,
        values: &[FixValue],
        now_ms: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<FixApplied> {
        if values.is_empty() {
            return Ok(FixApplied::default());
        }
        if values.len() > MAX_EDIT_TRACKS * 4 {
            return Err(DbError::Invalid("too many changes"));
        }
        // Parse everything before opening the transaction: a bad value fails the whole action.
        let parsed = values
            .iter()
            .map(|(id, field, value)| Ok((*id, parse_value(*field, value.as_deref())?)))
            .collect::<Result<Vec<_>>>()?;
        self.write(|tx| {
            let batch =
                Batch::begin_as(tx, FIX_LABEL, now_ms, FieldSource::Fix, LockPolicy::Respect)?;
            let mut locked_skipped = 0u32;
            for (i, (id, fields)) in parsed.iter().enumerate() {
                if i % 1024 == 1023 && cancelled() {
                    return Err(DbError::Cancelled);
                }
                for (field, value) in fields {
                    if batch.set_track_field(tx, *id, *field, value, now_ms)? == Written::Locked {
                        locked_skipped += 1;
                    }
                }
            }
            let changes: i64 = tx.query_row(
                "SELECT count(*) FROM edit_log WHERE batch_id = ?1",
                [batch.id()],
                |r| r.get(0),
            )?;
            if changes == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(FixApplied {
                changes: u32::try_from(changes).unwrap_or(u32::MAX),
                locked_skipped,
            })
        })
    }
}

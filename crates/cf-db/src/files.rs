//! Missing files and Relocate (LIB-08): the data side. Finding files is `cf-scan`'s job.

use rusqlite::params;
use serde_json::Value as Json;

use crate::{
    Db, Result,
    history::{Batch, TrackField},
};

/// Undo label of a relocate batch (i18n key).
pub const RELOCATE_LABEL: &str = "history.relocate";

/// A track's stored location, for the missing-file check and Relocate.
#[derive(Debug, Clone)]
pub struct TrackPath {
    pub id: i64,
    /// Stored library path (NFC, forward slashes), before any drive remap.
    pub path: String,
    pub file_size: Option<i64>,
    pub missing: bool,
}

/// A track Relocate wants to point at a new file.
#[derive(Debug, Clone)]
pub struct Move {
    pub track_id: i64,
    pub new_path: String,
}

/// What the Relocate preview shows per track.
#[derive(Debug, Clone)]
pub struct TrackBrief {
    pub id: i64,
    pub path: String,
    pub title: Option<String>,
    pub artist: Option<String>,
}

impl Db {
    /// Path, title and artist of the given tracks (unknown ids are skipped).
    pub fn track_briefs(&self, ids: &[i64]) -> Result<Vec<TrackBrief>> {
        self.read(|conn| {
            let mut stmt =
                conn.prepare_cached("SELECT path, title, artist FROM track WHERE id = ?1")?;
            let mut out = Vec::with_capacity(ids.len());
            for &id in ids {
                let mut rows = stmt.query_map([id], |r| {
                    Ok(TrackBrief {
                        id,
                        path: r.get(0)?,
                        title: r.get(1)?,
                        artist: r.get(2)?,
                    })
                })?;
                if let Some(brief) = rows.next().transpose()? {
                    out.push(brief);
                }
            }
            Ok(out)
        })
    }

    /// Every track's location (`only_missing`: just the ones flagged missing).
    pub fn track_paths(&self, only_missing: bool) -> Result<Vec<TrackPath>> {
        self.read(|conn| {
            let sql = if only_missing {
                "SELECT id, path, file_size, missing FROM track WHERE missing = 1"
            } else {
                "SELECT id, path, file_size, missing FROM track"
            };
            let mut stmt = conn.prepare_cached(sql)?;
            let rows = stmt.query_map([], |r| {
                Ok(TrackPath {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    file_size: r.get(2)?,
                    missing: r.get::<_, i64>(3)? != 0,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Stores the result of a missing-file check. Derived state, so not in the undo history.
    /// Returns how many flags changed.
    pub fn set_missing_flags(&self, flags: &[(i64, bool)]) -> Result<usize> {
        self.write(|tx| {
            let mut stmt =
                tx.prepare_cached("UPDATE track SET missing = ?2 WHERE id = ?1 AND missing != ?2")?;
            let mut changed = 0;
            for (id, missing) in flags {
                changed += stmt.execute(params![id, i64::from(*missing)])?;
            }
            Ok(changed)
        })
    }

    pub fn missing_count(&self) -> Result<u32> {
        self.read(|conn| {
            let n: i64 = conn
                .prepare_cached("SELECT count(*) FROM track WHERE missing = 1")?
                .query_row([], |r| r.get(0))?;
            Ok(u32::try_from(n).unwrap_or(u32::MAX))
        })
    }

    /// Points tracks at their new files as one undoable action. Moves whose target already
    /// belongs to another track are skipped (that's a duplicate, not a relocation). Returns how
    /// many tracks were relocated.
    pub fn relocate(&self, moves: &[Move], now_ms: i64) -> Result<usize> {
        self.write(|tx| {
            let batch = Batch::begin(tx, RELOCATE_LABEL, now_ms)?;
            let mut taken = tx.prepare_cached("SELECT 1 FROM track WHERE path = ?1")?;
            let mut done = 0;
            for m in moves {
                if taken.exists([&m.new_path])? {
                    continue;
                }
                batch.set_track_field(
                    tx,
                    m.track_id,
                    TrackField::Path,
                    &Json::String(m.new_path.clone()),
                    now_ms,
                )?;
                batch.set_track_field(
                    tx,
                    m.track_id,
                    TrackField::Missing,
                    &Json::from(0),
                    now_ms,
                )?;
                done += 1;
            }
            Ok(done)
        })
    }
}

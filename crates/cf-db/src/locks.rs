//! Field locks and provenance (SAFE-08): lock management as one undo step, the per-field
//! provenance the inspector shows, and counts of what a writer would skip.

use std::collections::HashSet;

use rusqlite::Connection;
use serde::Serialize;
use specta::Type;

use crate::{
    Db, DbError, Result,
    edit::{EditField, MAX_EDIT_TRACKS},
    history::{Batch, FieldSource, TrackField},
};

/// Undo label of locking fields (i18n key).
pub const LOCK_LABEL: &str = "history.lockFields";
/// Undo label of unlocking fields (i18n key).
pub const UNLOCK_LABEL: &str = "history.unlockFields";
/// Most fields one lock action may name.
const MAX_FIELDS: usize = 64;

/// Provenance of one field of a track.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldMetaInfo {
    /// The `track` column (`genre`, `key_camelot`…).
    pub field: String,
    pub source: FieldSource,
    pub locked: bool,
}

/// Provenance rows of one track (only fields with a known source or a lock).
pub(crate) fn field_meta(conn: &Connection, track_id: i64) -> Result<Vec<FieldMetaInfo>> {
    let mut stmt = conn.prepare_cached(
        "SELECT field, source, locked FROM field_meta WHERE track_id = ?1 ORDER BY field",
    )?;
    let rows = stmt.query_map([track_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (field, source, locked) = row?;
        out.push(FieldMetaInfo {
            field,
            source: FieldSource::parse(&source).unwrap_or_default(),
            locked: locked != 0,
        });
    }
    Ok(out)
}

impl Db {
    /// Locks or unlocks `fields` on every track as one undoable action. Returns how many
    /// (track, field) locks changed (0 = nothing to do, and no history entry is left behind).
    pub fn set_fields_locked(
        &self,
        ids: &[i64],
        fields: &[TrackField],
        locked: bool,
        now_ms: i64,
    ) -> Result<u32> {
        if ids.is_empty() || ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
        if fields.is_empty() || fields.len() > MAX_FIELDS {
            return Err(DbError::Invalid("field count out of range"));
        }
        // Key notations share one lock; file location and flags can't be locked.
        let mut seen = HashSet::new();
        let mut targets = Vec::new();
        for f in fields {
            if matches!(
                f,
                TrackField::Path | TrackField::Missing | TrackField::Incoming
            ) {
                return Err(DbError::Invalid("field can't be locked"));
            }
            let f = f.lock_key();
            if seen.insert(f) {
                targets.push(f);
            }
        }
        self.write(|tx| {
            let label = if locked { LOCK_LABEL } else { UNLOCK_LABEL };
            let batch = Batch::begin(tx, label, now_ms)?;
            let mut changed = 0u32;
            for &id in ids {
                for &f in &targets {
                    if batch.set_field_lock(tx, id, f, locked, now_ms)? {
                        changed += 1;
                    }
                }
            }
            if changed == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(changed)
        })
    }

    /// How many of the `(track, field)` pairs are locked: what a writer would skip.
    pub fn locked_count(&self, pairs: &[(i64, EditField)]) -> Result<u32> {
        if pairs.is_empty() {
            return Ok(0);
        }
        let ids: Vec<i64> = pairs
            .iter()
            .map(|p| p.0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let json = serde_json::to_string(&ids)?;
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT track_id, field FROM field_meta
                 WHERE locked = 1 AND track_id IN (SELECT value FROM json_each(?1))",
            )?;
            let rows = stmt.query_map([&json], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            let locked = rows.collect::<std::result::Result<HashSet<_>, _>>()?;
            let n = pairs
                .iter()
                .filter(|(id, f)| {
                    locked.contains(&(*id, f.track_field().lock_key().column().to_owned()))
                })
                .count();
            Ok(u32::try_from(n).unwrap_or(u32::MAX))
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use serde_json::Value as Json;

    use super::*;
    use crate::history::{FieldSource, LockPolicy, Written};

    fn db() -> Db {
        let path = std::env::temp_dir().join(format!("cf-db-locks-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        db.write(|tx| {
            tx.execute(
                "INSERT INTO track (id, path, path_lc, title, date_added, date_modified)
                 VALUES (1, '/m/a.mp3', '/m/a.mp3', 'Old', 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        db
    }

    #[test]
    fn locked_field_is_skipped_except_by_override_and_undo() {
        let db = db();
        assert_eq!(
            db.set_fields_locked(&[1], &[TrackField::Title], true, 1)
                .unwrap(),
            1
        );
        let w = db
            .write(|tx| {
                let fix = Batch::begin_as(
                    tx,
                    "history.smartFix",
                    2,
                    FieldSource::Fix,
                    LockPolicy::Respect,
                )?;
                fix.set_track_field(tx, 1, TrackField::Title, &Json::from("Fixed"), 2)
            })
            .unwrap();
        assert_eq!(w, Written::Locked);
        let w = db
            .write(|tx| {
                let user = Batch::begin_as(
                    tx,
                    "history.edit",
                    3,
                    FieldSource::User,
                    LockPolicy::Override,
                )?;
                user.set_track_field(tx, 1, TrackField::Title, &Json::from("Mine"), 3)
            })
            .unwrap();
        assert_eq!(w, Written::Changed);
        db.undo(4).unwrap(); // the edit
        db.undo(4).unwrap(); // the (empty) fix batch
        db.undo(5).unwrap(); // the lock
        let locked: i64 = db
            .read(|c| {
                Ok(c.query_row(
                    "SELECT count(*) FROM field_meta WHERE locked = 1",
                    [],
                    |r| r.get(0),
                )?)
            })
            .unwrap();
        assert_eq!(locked, 0);
        db.redo(6).unwrap();
        assert_eq!(db.locked_count(&[(1, EditField::Title)]).unwrap(), 1);
    }
}

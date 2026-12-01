//! Genre & artist cleanup (FIX-05/06): a field's distinct values with track counts, renaming or
//! merging values (one undoable action), clearing them, locking values, and copying values into
//! custom tags. Which values look alike is decided in `cf-tags::cleanup`.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::{OptionalExtension, params};

use crate::{
    Db, DbError, Result,
    edit::{EditField, parse_value},
    history::Batch,
    tags::TAG_LABEL,
};

/// Undo label of a cleanup rename/merge/clear (i18n key).
pub const CLEANUP_LABEL: &str = "history.cleanup";
/// Most values one action may name.
pub const MAX_VALUES: usize = 10_000;
const LOCKS_KEY: &str = "cleanup_locks";
const MAX_TAG_NAME: usize = 64;

/// Fields the cleanup screens work on (closed: the column name comes from [`EditField`]).
pub fn is_cleanup_field(field: EditField) -> bool {
    matches!(
        field,
        EditField::Genre
            | EditField::Artist
            | EditField::Remixer
            | EditField::Composer
            | EditField::AlbumArtist
            | EditField::Label
    )
}

fn check_field(field: EditField) -> Result<&'static str> {
    if is_cleanup_field(field) {
        Ok(field.column())
    } else {
        Err(DbError::Invalid("field can't be cleaned up"))
    }
}

fn field_key(field: EditField) -> String {
    field.column().to_owned()
}

impl Db {
    /// Distinct non-blank values of `field` (exact text, so spelling variants stay separate) with
    /// how many tracks carry each, most-used first.
    pub fn field_values(&self, field: EditField) -> Result<Vec<(String, u32)>> {
        let col = check_field(field)?;
        self.read(|conn| {
            let sql = format!(
                "SELECT {col}, count(*) FROM track WHERE trim(coalesce({col}, '')) != ''
                 GROUP BY {col} ORDER BY count(*) DESC, {col}"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    u32::try_from(r.get::<_, i64>(1)?).unwrap_or(u32::MAX),
                ))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Tracks whose `field` is exactly one of `values`.
    fn tracks_with(
        tx: &rusqlite::Transaction<'_>,
        col: &str,
        values_json: &str,
    ) -> Result<Vec<(i64, String)>> {
        let sql = format!(
            "SELECT id, {col} FROM track WHERE {col} IN (SELECT value FROM json_each(?1)) ORDER BY id"
        );
        let mut stmt = tx.prepare_cached(&sql)?;
        let rows = stmt.query_map([values_json], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    /// Sets every track whose value in one of `fields` is exactly one of `from` to `to` (`None` =
    /// clear) — rename, merge and delete — as one undoable action. Locked values (of the first
    /// field) can't be renamed. Returns how many track fields changed.
    pub fn rename_values(
        &self,
        fields: &[EditField],
        from: &[String],
        to: Option<&str>,
        now_ms: i64,
    ) -> Result<usize> {
        if from.is_empty() || from.len() > MAX_VALUES || fields.is_empty() || fields.len() > 6 {
            return Err(DbError::Invalid("value count out of range"));
        }
        let cols = fields
            .iter()
            .map(|f| check_field(*f).map(|c| (*f, c)))
            .collect::<Result<Vec<_>>>()?;
        let locked = self.value_locks(fields[0])?;
        if from.iter().any(|v| locked.contains(v)) {
            return Err(DbError::Invalid("a locked value can't be changed"));
        }
        let json = serde_json::to_string(from)?;
        self.write(|tx| {
            let batch = Batch::begin(tx, CLEANUP_LABEL, now_ms)?;
            for (field, col) in &cols {
                let parsed = parse_value(*field, to)?;
                for (id, _) in Self::tracks_with(tx, col, &json)? {
                    for (track_field, value) in &parsed {
                        batch.set_track_field(tx, id, *track_field, value, now_ms)?;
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
            Ok(usize::try_from(changes).unwrap_or(0))
        })
    }

    /// Locked values of `field`: never suggested for merging, never renamed.
    pub fn value_locks(&self, field: EditField) -> Result<BTreeSet<String>> {
        Ok(self
            .all_locks()?
            .remove(&field_key(field))
            .unwrap_or_default())
    }

    fn all_locks(&self) -> Result<BTreeMap<String, BTreeSet<String>>> {
        self.read(|conn| {
            let raw: Option<String> = conn
                .prepare_cached("SELECT value FROM setting WHERE key = ?1")?
                .query_row([LOCKS_KEY], |r| r.get(0))
                .optional()?;
            Ok(raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default())
        })
    }

    /// Locks (or unlocks) values of `field`.
    pub fn set_value_locks(&self, field: EditField, values: &[String], locked: bool) -> Result<()> {
        check_field(field)?;
        if values.len() > MAX_VALUES {
            return Err(DbError::Invalid("value count out of range"));
        }
        let mut all = self.all_locks()?;
        let set = all.entry(field_key(field)).or_default();
        for v in values {
            if locked {
                set.insert(v.clone());
            } else {
                set.remove(v);
            }
        }
        if set.len() > MAX_VALUES {
            return Err(DbError::Invalid("too many locked values"));
        }
        let json = serde_json::to_string(&all)?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [LOCKS_KEY, json.as_str()],
            )?;
            Ok(())
        })
    }

    /// Copies values of `field` into custom tags of the category named `category` (created if
    /// needed): one tag per value, added to the tracks carrying it. Tag creation stays; adding
    /// them to tracks is one undoable action. Returns how many tracks got a tag.
    pub fn values_to_tags(
        &self,
        field: EditField,
        values: &[String],
        category: &str,
        now_ms: i64,
    ) -> Result<usize> {
        let col = check_field(field)?;
        let category = category.trim();
        if values.is_empty() || values.len() > MAX_VALUES {
            return Err(DbError::Invalid("value count out of range"));
        }
        if category.is_empty() || category.chars().count() > MAX_TAG_NAME {
            return Err(DbError::Invalid("category name length out of range"));
        }
        let names: Vec<(String, String)> = values
            .iter()
            .map(|v| {
                (
                    v.clone(),
                    v.trim().chars().take(MAX_TAG_NAME).collect::<String>(),
                )
            })
            .filter(|(_, name)| !name.is_empty())
            .collect();
        self.write(|tx| {
            let cat_id = if let Some(id) = tx
                .query_row(
                    "SELECT id FROM tag_category WHERE name = ?1 COLLATE NOCASE",
                    [category],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
            {
                id
            } else {
                    let n: i64 = tx.query_row("SELECT count(*) FROM tag_category", [], |r| r.get(0))?;
                    if n >= crate::tags::MAX_CATEGORIES {
                        return Err(DbError::Invalid("too many categories"));
                    }
                    tx.execute(
                        "INSERT INTO tag_category (name, sort_index)
                         VALUES (?1, (SELECT coalesce(max(sort_index), 0) + 1 FROM tag_category))",
                        [category],
                    )?;
                    tx.last_insert_rowid()
            };
            let batch = Batch::begin(tx, TAG_LABEL, now_ms)?;
            let mut changed = 0;
            for (value, name) in &names {
                let tag_id = if let Some(id) = tx
                    .query_row(
                        "SELECT id FROM tag WHERE category_id = ?1 AND name = ?2 COLLATE NOCASE",
                        params![cat_id, name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()?
                {
                    id
                } else {
                        let n: i64 = tx.query_row("SELECT count(*) FROM tag", [], |r| r.get(0))?;
                        if n >= crate::tags::MAX_TAGS {
                            return Err(DbError::Invalid("too many tags"));
                        }
                        tx.execute(
                            "INSERT INTO tag (category_id, name, sort_index)
                             VALUES (?1, ?2, (SELECT coalesce(max(sort_index), 0) + 1 FROM tag WHERE category_id = ?1))",
                            params![cat_id, name],
                        )?;
                        tx.last_insert_rowid()
                };
                let one = serde_json::to_string(&[value])?;
                for (id, _) in Self::tracks_with(tx, col, &one)? {
                    if batch.set_track_tag(tx, id, tag_id, true)? {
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
}

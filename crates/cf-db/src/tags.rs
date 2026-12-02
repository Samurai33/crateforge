//! Custom tags with categories (TAG-03): e.g. Vibe → Dark, Uplifting; Situation → Warm-up, Peak.
//! Adding/removing tags on tracks is undoable (history logs `track_tag` entries); renaming and
//! deleting tags and categories is not (the UI asks before deleting).

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use cf_core::color::TrackColor;

use crate::{Db, DbError, Result, edit::MAX_EDIT_TRACKS, history::Batch};

/// Most ids one reorder call may carry.
const MAX_REORDER: usize = 10_000;
/// Undo label of tagging (i18n key).
pub const TAG_LABEL: &str = "history.tag";
const MAX_NAME: usize = 64;
const MAX_CATEGORIES: i64 = 64;
const MAX_TAGS: i64 = 1024;

/// A tag as shown on a track (grid chips, inspector).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TagChip {
    pub id: f64,
    pub name: String,
    /// The category's name: what the color dot stands for (assistive tech reads it, not the color).
    pub category: String,
    /// The category's color, if it has one.
    pub color: Option<TrackColor>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub id: f64,
    pub name: String,
    /// Tracks carrying this tag.
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TagCategory {
    pub id: f64,
    pub name: String,
    pub color: Option<TrackColor>,
    pub tags: Vec<TagInfo>,
}

/// Trims, drops control characters, enforces 1–64 characters.
fn clean_name(name: &str) -> Result<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(DbError::Invalid("name must be 1–64 characters"));
    }
    Ok(name.to_owned())
}

/// The category named `name` (case-insensitive), created at the end if missing.
pub(crate) fn ensure_category(tx: &rusqlite::Transaction<'_>, name: &str) -> Result<i64> {
    let name = clean_name(name)?;
    if let Some(id) = tx
        .query_row(
            "SELECT id FROM tag_category WHERE name = ?1 COLLATE NOCASE",
            [&name],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let n: i64 = tx.query_row("SELECT count(*) FROM tag_category", [], |r| r.get(0))?;
    if n >= MAX_CATEGORIES {
        return Err(DbError::Invalid("too many categories"));
    }
    tx.execute(
        "INSERT INTO tag_category (name, sort_index)
         VALUES (?1, (SELECT coalesce(max(sort_index), 0) + 1 FROM tag_category))",
        [&name],
    )?;
    Ok(tx.last_insert_rowid())
}

/// The tag `name` in `category_id` (case-insensitive), created at the end if missing.
pub(crate) fn ensure_tag(
    tx: &rusqlite::Transaction<'_>,
    category_id: i64,
    name: &str,
) -> Result<i64> {
    let name = clean_name(name)?;
    if let Some(id) = tx
        .query_row(
            "SELECT id FROM tag WHERE category_id = ?1 AND name = ?2 COLLATE NOCASE",
            params![category_id, name],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(id);
    }
    let n: i64 = tx.query_row("SELECT count(*) FROM tag", [], |r| r.get(0))?;
    if n >= MAX_TAGS {
        return Err(DbError::Invalid("too many tags"));
    }
    tx.execute(
        "INSERT INTO tag (category_id, name, sort_index)
         VALUES (?1, ?2, (SELECT coalesce(max(sort_index), 0) + 1 FROM tag WHERE category_id = ?1))",
        params![category_id, name],
    )?;
    Ok(tx.last_insert_rowid())
}

/// SQL that reads a track's chips as a JSON array (`t` = the track alias).
pub(crate) const CHIPS_SQL: &str = "(SELECT json_group_array(json_object('id', g.id, 'name', g.name, \
     'category', c.name, 'color', c.color)) FROM track_tag tt JOIN tag g ON g.id = tt.tag_id \
     JOIN tag_category c ON c.id = g.category_id WHERE tt.track_id = t.id)";

/// Parses [`CHIPS_SQL`] output; sorted by name.
pub(crate) fn parse_chips(json: Option<String>) -> Vec<TagChip> {
    #[derive(Deserialize)]
    struct Raw {
        id: i64,
        name: String,
        #[serde(default)]
        category: String,
        color: Option<i64>,
    }
    let mut chips: Vec<TagChip> = json
        .and_then(|j| serde_json::from_str::<Vec<Raw>>(&j).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|r| TagChip {
            #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
            id: r.id as f64,
            name: r.name,
            category: r.category,
            color: r
                .color
                .and_then(|v| u32::try_from(v).ok())
                .map(TrackColor::nearest),
        })
        .collect();
    chips.sort_by_key(|a| a.name.to_lowercase());
    chips
}

impl Db {
    /// Every category with its tags and how many tracks carry each.
    pub fn tags(&self) -> Result<Vec<TagCategory>> {
        self.read(|conn| {
            let mut cats = conn.prepare_cached(
                "SELECT id, name, color FROM tag_category ORDER BY sort_index, name COLLATE NOCASE",
            )?;
            let mut tags = conn.prepare_cached(
                "SELECT g.id, g.name, (SELECT count(*) FROM track_tag tt WHERE tt.tag_id = g.id)
                 FROM tag g WHERE g.category_id = ?1 ORDER BY g.sort_index, g.name COLLATE NOCASE",
            )?;
            let rows: Vec<(i64, String, Option<i64>)> = cats
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<std::result::Result<_, _>>()?;
            #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
            rows.into_iter()
                .map(|(id, name, color)| {
                    let list = tags
                        .query_map([id], |r| {
                            Ok(TagInfo {
                                id: r.get::<_, i64>(0)? as f64,
                                name: r.get(1)?,
                                count: u32::try_from(r.get::<_, i64>(2)?).unwrap_or(u32::MAX),
                            })
                        })?
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    Ok(TagCategory {
                        id: id as f64,
                        name,
                        color: color
                            .and_then(|v| u32::try_from(v).ok())
                            .map(TrackColor::nearest),
                        tags: list,
                    })
                })
                .collect()
        })
    }

    pub fn create_category(&self, name: &str, color: Option<TrackColor>) -> Result<i64> {
        let name = clean_name(name)?;
        self.write(|tx| {
            let n: i64 = tx.query_row("SELECT count(*) FROM tag_category", [], |r| r.get(0))?;
            if n >= MAX_CATEGORIES {
                return Err(DbError::Invalid("too many categories"));
            }
            if tx
                .query_row(
                    "SELECT 1 FROM tag_category WHERE name = ?1 COLLATE NOCASE",
                    [&name],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                return Err(DbError::Conflict("a category with this name exists"));
            }
            tx.execute(
                "INSERT INTO tag_category (name, color, sort_index)
                 VALUES (?1, ?2, (SELECT coalesce(max(sort_index), 0) + 1 FROM tag_category))",
                params![name, color.map(TrackColor::rgb)],
            )?;
            Ok(tx.last_insert_rowid())
        })
    }

    pub fn update_category(&self, id: i64, name: &str, color: Option<TrackColor>) -> Result<()> {
        let name = clean_name(name)?;
        self.write(|tx| {
            if tx
                .query_row(
                    "SELECT 1 FROM tag_category WHERE name = ?1 COLLATE NOCASE AND id != ?2",
                    params![name, id],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            {
                return Err(DbError::Conflict("a category with this name exists"));
            }
            let n = tx.execute(
                "UPDATE tag_category SET name = ?1, color = ?2 WHERE id = ?3",
                params![name, color.map(TrackColor::rgb), id],
            )?;
            if n == 0 {
                return Err(DbError::Invalid("category not found"));
            }
            Ok(())
        })
    }

    /// Deletes a category, its tags and their assignments (the UI confirms first; not undoable).
    pub fn delete_category(&self, id: i64) -> Result<()> {
        self.write(|tx| {
            forget_tag_history(
                tx,
                "SELECT CAST(id AS TEXT) FROM tag WHERE category_id = ?1",
                id,
            )?;
            tx.execute(
                "DELETE FROM track_tag WHERE tag_id IN (SELECT id FROM tag WHERE category_id = ?1)",
                [id],
            )?;
            tx.execute("DELETE FROM tag WHERE category_id = ?1", [id])?;
            tx.execute("DELETE FROM tag_category WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    pub fn create_tag(&self, category_id: i64, name: &str) -> Result<i64> {
        let name = clean_name(name)?;
        self.write(|tx| {
            let n: i64 = tx.query_row("SELECT count(*) FROM tag", [], |r| r.get(0))?;
            if n >= MAX_TAGS {
                return Err(DbError::Invalid("too many tags"));
            }
            check_tag_name(tx, category_id, &name, None)?;
            tx.execute(
                "INSERT INTO tag (category_id, name, sort_index)
                 VALUES (?1, ?2, (SELECT coalesce(max(sort_index), 0) + 1 FROM tag WHERE category_id = ?1))",
                params![category_id, name],
            )
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _)
                    if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    DbError::Invalid("category not found")
                }
                other => other.into(),
            })?;
            Ok(tx.last_insert_rowid())
        })
    }

    pub fn rename_tag(&self, id: i64, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        self.write(|tx| {
            let category: i64 = tx
                .query_row("SELECT category_id FROM tag WHERE id = ?1", [id], |r| {
                    r.get(0)
                })
                .optional()?
                .ok_or(DbError::Invalid("tag not found"))?;
            check_tag_name(tx, category, &name, Some(id))?;
            tx.execute("UPDATE tag SET name = ?1 WHERE id = ?2", params![name, id])?;
            Ok(())
        })
    }

    /// Deletes a tag and its assignments (the UI confirms first; not undoable).
    pub fn delete_tag(&self, id: i64) -> Result<()> {
        self.write(|tx| {
            forget_tag_history(tx, "SELECT CAST(?1 AS TEXT)", id)?;
            tx.execute("DELETE FROM track_tag WHERE tag_id = ?1", [id])?;
            tx.execute("DELETE FROM tag WHERE id = ?1", [id])?;
            Ok(())
        })
    }

    /// Orders the categories as listed (`sort_index` = position). Ids not listed keep their
    /// relative order after the listed ones.
    pub fn reorder_categories(&self, ids_in_order: &[i64]) -> Result<()> {
        if ids_in_order.len() > MAX_REORDER {
            return Err(DbError::Invalid("too many categories"));
        }
        self.write(|tx| {
            let mut stmt =
                tx.prepare_cached("UPDATE tag_category SET sort_index = ?2 WHERE id = ?1")?;
            for (i, id) in ids_in_order.iter().enumerate() {
                stmt.execute(params![id, i64::try_from(i).unwrap_or(i64::MAX)])?;
            }
            let rest = ids_in_order.len();
            let mut unlisted = tx.prepare_cached(
                "SELECT id FROM tag_category WHERE id NOT IN (SELECT value FROM json_each(?1))
                 ORDER BY sort_index, name COLLATE NOCASE",
            )?;
            let json = serde_json::to_string(ids_in_order)?;
            let others: Vec<i64> = unlisted
                .query_map([&json], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            for (i, id) in others.iter().enumerate() {
                stmt.execute(params![id, i64::try_from(rest + i).unwrap_or(i64::MAX)])?;
            }
            Ok(())
        })
    }

    /// Orders the tags of a category as listed (`sort_index` = position); tags of other
    /// categories in the list are ignored. Unlisted tags follow in their old order.
    pub fn reorder_tags(&self, category_id: i64, ids_in_order: &[i64]) -> Result<()> {
        if ids_in_order.len() > MAX_REORDER {
            return Err(DbError::Invalid("too many tags"));
        }
        self.write(|tx| {
            let mut stmt = tx.prepare_cached(
                "UPDATE tag SET sort_index = ?3 WHERE id = ?1 AND category_id = ?2",
            )?;
            let mut pos = 0i64;
            for id in ids_in_order {
                pos += i64::try_from(stmt.execute(params![id, category_id, pos])?).unwrap_or(0);
            }
            let json = serde_json::to_string(ids_in_order)?;
            let mut unlisted = tx.prepare_cached(
                "SELECT id FROM tag WHERE category_id = ?1
                 AND id NOT IN (SELECT value FROM json_each(?2))
                 ORDER BY sort_index, name COLLATE NOCASE",
            )?;
            let others: Vec<i64> = unlisted
                .query_map(params![category_id, json], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            for id in others {
                stmt.execute(params![id, category_id, pos])?;
                pos += 1;
            }
            Ok(())
        })
    }

    /// Adds (`on`) or removes a tag on the given tracks, as one undoable action. Returns how many
    /// tracks changed (0 leaves no history entry).
    pub fn set_tag(&self, track_ids: &[i64], tag_id: i64, on: bool, now_ms: i64) -> Result<usize> {
        if track_ids.is_empty() || track_ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
        self.write(|tx| {
            let exists = tx
                .query_row("SELECT 1 FROM tag WHERE id = ?1", [tag_id], |_| Ok(()))
                .optional()?
                .is_some();
            if !exists {
                return Err(DbError::Invalid("tag not found"));
            }
            let batch = Batch::begin(tx, TAG_LABEL, now_ms)?;
            let mut changed = 0;
            for &id in track_ids {
                let known = tx
                    .prepare_cached("SELECT 1 FROM track WHERE id = ?1")?
                    .exists([id])?;
                if known && batch.set_track_tag(tx, id, tag_id, on)? {
                    changed += 1;
                }
            }
            if changed == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(changed)
        })
    }
}

fn check_tag_name(
    tx: &rusqlite::Transaction<'_>,
    category_id: i64,
    name: &str,
    except: Option<i64>,
) -> Result<()> {
    let dup = tx
        .query_row(
            "SELECT 1 FROM tag WHERE category_id = ?1 AND name = ?2 COLLATE NOCASE AND id != ?3",
            params![category_id, name, except.unwrap_or(-1)],
            |_| Ok(()),
        )
        .optional()?;
    if dup.is_some() {
        return Err(DbError::Conflict(
            "a tag with this name exists in the category",
        ));
    }
    Ok(())
}

/// Drops undo/redo entries of deleted tags, and batches left empty by that. Tag ids can be reused
/// by a new tag (`INTEGER PRIMARY KEY`), so an old entry would otherwise re-apply to the wrong tag.
/// `tag_ids` is a fixed query (never user text) yielding tag ids as text, with `?1` = `param`.
fn forget_tag_history(
    tx: &rusqlite::Transaction<'_>,
    tag_ids: &'static str,
    param: i64,
) -> Result<()> {
    let in_ids = format!("entity = 'track_tag' AND field IN ({tag_ids})");
    let affected: Vec<i64> = tx
        .prepare(&format!(
            "SELECT DISTINCT batch_id FROM edit_log WHERE {in_ids}"
        ))?
        .query_map([param], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    tx.execute(&format!("DELETE FROM edit_log WHERE {in_ids}"), [param])?;
    let mut empty = tx.prepare_cached(
        "DELETE FROM edit_batch WHERE id = ?1
         AND NOT EXISTS (SELECT 1 FROM edit_log WHERE batch_id = ?1)
         AND NOT EXISTS (SELECT 1 FROM file_ops_log WHERE batch_id = ?1)",
    )?;
    for batch in affected {
        empty.execute([batch])?;
    }
    Ok(())
}

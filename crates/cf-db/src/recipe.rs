//! Storage side of edit recipes (TAG-10). The steps run in `cf-tags::recipe`; this module reads
//! the values they need and writes the result — field values, custom tags, Incoming, date added,
//! playlist removals — as one undoable action. The preview is the same write in a transaction
//! that is rolled back, so it shows exactly what apply will do.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Transaction, params};
use serde::Serialize;
use serde_json::Value as Json;
use specta::Type;

use crate::{
    Db, DbError, Result,
    edit::{EditField, MAX_EDIT_TRACKS, parse_value},
    history::{Batch, TrackField, Written},
    playlists::{Aspect, read_aspect},
};

/// Undo label of a recipe (i18n key).
pub const RECIPE_LABEL: &str = "history.recipe";
const PREVIEW_ROWS: usize = 200;
const CANCEL_EVERY: usize = 1024;

/// A non-field action for one track (ids already checked to be integers).
#[derive(Debug, Clone, PartialEq)]
pub enum RecipeAction {
    AddTags {
        category: String,
        names: Vec<String>,
    },
    ReplaceTag {
        from: i64,
        to: i64,
    },
    ClearTags {
        category: Option<i64>,
    },
    MarkIncoming(bool),
    RemoveFromPlaylists,
    DateAddedFromFile,
}

/// Everything a recipe does to one track.
#[derive(Debug, Clone, Default)]
pub struct TrackOps {
    pub id: i64,
    /// New text per field (`None` = clear), only for fields whose value changed.
    pub fields: Vec<(EditField, Option<String>)>,
    pub actions: Vec<RecipeAction>,
}

/// One line of the preview.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RecipeChange {
    /// `field` is the column (`title`, `incoming`, `date_added`…).
    #[serde(rename_all = "camelCase")]
    Field {
        track_id: f64,
        title: Option<String>,
        field: String,
        old: Option<String>,
        new: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Tag {
        track_id: f64,
        title: Option<String>,
        /// `Category: Tag`.
        tag: String,
        added: bool,
    },
    Playlist {
        name: String,
        removed: u32,
    },
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecipePreview {
    pub changes: u32,
    pub tracks: u32,
    pub sample: Vec<RecipeChange>,
    /// Values left out because their field is locked on that track (SAFE-08).
    pub locked_skipped: u32,
}

/// Result of [`Db::apply_recipe`].
#[derive(Debug, Clone, Copy, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecipeApplied {
    /// Values written.
    pub changes: u32,
    /// Values skipped because their field is locked.
    pub locked_skipped: u32,
}

impl Db {
    /// `(track id, values of `fields` as text)` for the given tracks, in id order.
    pub fn recipe_values(
        &self,
        ids: &[i64],
        fields: &[EditField],
    ) -> Result<Vec<(i64, Vec<Option<String>>)>> {
        if ids.is_empty() || ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
        let json = serde_json::to_string(ids)?;
        // Columns from the closed EditField set.
        let cols = fields
            .iter()
            .map(|f| format!("CAST({} AS TEXT)", f.column()))
            .collect::<Vec<_>>()
            .join(", ");
        self.read(|conn| {
            let sql = format!(
                "SELECT id, {cols} FROM track WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY id"
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let rows = stmt.query_map([&json], |r| {
                let mut values = Vec::with_capacity(fields.len());
                for i in 0..fields.len() {
                    values.push(r.get::<_, Option<String>>(i + 1)?);
                }
                Ok((r.get::<_, i64>(0)?, values))
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Applies the recipe's result as one undoable action. Returns how many values changed.
    pub fn apply_recipe(
        &self,
        ops: &[TrackOps],
        now_ms: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<RecipeApplied> {
        self.write(|tx| {
            let (batch, locked_skipped) = write_ops(tx, ops, now_ms, cancelled)?;
            let changes = count(tx, batch)?;
            if changes == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(RecipeApplied {
                changes: u32::try_from(changes).unwrap_or(u32::MAX),
                locked_skipped,
            })
        })
    }

    /// Dry run of [`Db::apply_recipe`]: what would change, nothing kept.
    pub fn preview_recipe(&self, ops: &[TrackOps], now_ms: i64) -> Result<RecipePreview> {
        self.dry_run(|tx| {
            let (batch, locked_skipped) = write_ops(tx, ops, now_ms, &|| false)?;
            let mut p = preview(tx, batch)?;
            p.locked_skipped = locked_skipped;
            Ok(p)
        })
    }
}

fn count(tx: &Transaction<'_>, batch: Batch) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT count(*) FROM edit_log WHERE batch_id = ?1",
        [batch.id()],
        |r| r.get(0),
    )?)
}

fn write_ops(
    tx: &Transaction<'_>,
    ops: &[TrackOps],
    now_ms: i64,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Batch, u32)> {
    if ops.len() > MAX_EDIT_TRACKS {
        return Err(DbError::Invalid("track count out of range"));
    }
    check_ids(tx, ops)?;
    let batch = Batch::begin(tx, RECIPE_LABEL, now_ms)?;
    let mut locked_skipped = 0u32;
    let mut tag_ids: HashMap<(String, String), i64> = HashMap::new();
    let mut leave_playlists: HashSet<i64> = HashSet::new();
    for (i, op) in ops.iter().enumerate() {
        if i % CANCEL_EVERY == CANCEL_EVERY - 1 && cancelled() {
            return Err(DbError::Cancelled);
        }
        for (field, value) in &op.fields {
            for (f, v) in parse_value(*field, value.as_deref())? {
                if batch.set_track_field(tx, op.id, f, &v, now_ms)? == Written::Locked {
                    locked_skipped += 1;
                }
            }
        }
        for action in &op.actions {
            match action {
                RecipeAction::AddTags { category, names } => {
                    for name in names {
                        let key = (category.to_lowercase(), name.to_lowercase());
                        let tag = if let Some(id) = tag_ids.get(&key) {
                            *id
                        } else {
                            let cat = crate::tags::ensure_category(tx, category)?;
                            let id = crate::tags::ensure_tag(tx, cat, name)?;
                            tag_ids.insert(key, id);
                            id
                        };
                        batch.set_track_tag(tx, op.id, tag, true)?;
                    }
                }
                RecipeAction::ReplaceTag { from, to } => {
                    if batch.set_track_tag(tx, op.id, *from, false)? {
                        batch.set_track_tag(tx, op.id, *to, true)?;
                    }
                }
                RecipeAction::ClearTags { category } => {
                    let tags: Vec<i64> = {
                        let mut stmt = tx.prepare_cached(
                            "SELECT tt.tag_id FROM track_tag tt JOIN tag g ON g.id = tt.tag_id
                             WHERE tt.track_id = ?1 AND (?2 IS NULL OR g.category_id = ?2)",
                        )?;
                        stmt.query_map(params![op.id, category], |r| r.get(0))?
                            .collect::<std::result::Result<_, _>>()?
                    };
                    for tag in tags {
                        batch.set_track_tag(tx, op.id, tag, false)?;
                    }
                }
                RecipeAction::MarkIncoming(on) => {
                    batch.set_track_field(
                        tx,
                        op.id,
                        TrackField::Incoming,
                        &Json::from(i64::from(*on)),
                        now_ms,
                    )?;
                }
                RecipeAction::DateAddedFromFile => {
                    let mtime: Option<i64> = tx
                        .prepare_cached("SELECT file_mtime FROM track WHERE id = ?1")?
                        .query_row([op.id], |r| r.get(0))
                        .optional()?
                        .flatten();
                    if let Some(ms) = mtime.filter(|m| *m > 0)
                        && batch.set_track_field(
                            tx,
                            op.id,
                            TrackField::DateAdded,
                            &Json::from(ms),
                            now_ms,
                        )? == Written::Locked
                    {
                        locked_skipped += 1;
                    }
                }
                RecipeAction::RemoveFromPlaylists => {
                    leave_playlists.insert(op.id);
                }
            }
        }
    }

    leave_lists(tx, batch, &leave_playlists)?;
    Ok((batch, locked_skipped))
}

/// Tags and categories named by id must exist (they come from the webview).
fn check_ids(tx: &Transaction<'_>, ops: &[TrackOps]) -> Result<()> {
    let mut checked: HashSet<i64> = HashSet::new();
    for op in ops {
        for a in &op.actions {
            let (tags, cats): (Vec<i64>, Vec<i64>) = match a {
                RecipeAction::ReplaceTag { from, to } => (vec![*from, *to], vec![]),
                RecipeAction::ClearTags { category: Some(c) } => (vec![], vec![*c]),
                _ => continue,
            };
            for id in tags {
                if checked.insert(id) && !exists(tx, "SELECT 1 FROM tag WHERE id = ?1", id)? {
                    return Err(DbError::Invalid("tag not found"));
                }
            }
            for id in cats {
                if checked.insert(-id - 1)
                    && !exists(tx, "SELECT 1 FROM tag_category WHERE id = ?1", id)?
                {
                    return Err(DbError::Invalid("category not found"));
                }
            }
        }
    }

    Ok(())
}

/// Removes the given tracks from every playlist they are in (one list snapshot each).
fn leave_lists(tx: &Transaction<'_>, batch: Batch, leave_playlists: &HashSet<i64>) -> Result<()> {
    if leave_playlists.is_empty() {
        return Ok(());
    }
    let json = serde_json::to_string(&leave_playlists.iter().collect::<Vec<_>>())?;
    let lists: Vec<i64> = {
        let mut stmt = tx.prepare_cached(
            "SELECT DISTINCT p.id FROM playlist p JOIN playlist_track pt ON pt.playlist_id = p.id
             WHERE p.kind = 'playlist' AND pt.track_id IN (SELECT value FROM json_each(?1))
             ORDER BY p.id",
        )?;
        stmt.query_map([&json], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    for list in lists {
        let tracks = read_aspect(tx, list, Aspect::Tracks)?;
        let kept: Vec<Json> = tracks
            .as_array()
            .map(|a| {
                a.iter()
                    .filter(|t| t.as_i64().is_none_or(|id| !leave_playlists.contains(&id)))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        batch.set_list(tx, list, Aspect::Tracks, &Json::Array(kept))?;
    }
    Ok(())
}

fn exists(tx: &Transaction<'_>, sql: &str, id: i64) -> Result<bool> {
    Ok(tx.prepare_cached(sql)?.exists([id])?)
}

fn text(v: &str) -> Option<String> {
    match serde_json::from_str::<Json>(v).unwrap_or(Json::Null) {
        Json::Null => None,
        Json::String(s) => Some(s),
        other => Some(other.to_string()),
    }
}

/// Reads the dry-run batch back as preview lines.
fn preview(tx: &Transaction<'_>, batch: Batch) -> Result<RecipePreview> {
    let changes = u32::try_from(count(tx, batch)?).unwrap_or(u32::MAX);
    let tracks: i64 = tx.query_row(
        "SELECT count(DISTINCT entity_id) FROM edit_log
         WHERE batch_id = ?1 AND entity IN ('track', 'track_tag')",
        [batch.id()],
        |r| r.get(0),
    )?;
    let mut sample = Vec::new();
    let mut stmt = tx.prepare_cached(
        "SELECT l.entity, l.entity_id, l.field, l.old, l.new, t.title, p.name,
                (SELECT c.name || ': ' || g.name FROM tag g JOIN tag_category c ON c.id = g.category_id
                  WHERE l.entity = 'track_tag' AND g.id = CAST(l.field AS INTEGER))
         FROM edit_log l
         LEFT JOIN track t ON l.entity IN ('track', 'track_tag') AND t.id = l.entity_id
         LEFT JOIN playlist p ON l.entity = 'playlist' AND p.id = l.entity_id
         WHERE l.batch_id = ?1 ORDER BY l.id LIMIT ?2",
    )?;
    let limit = i64::try_from(PREVIEW_ROWS).unwrap_or(i64::MAX);
    let rows = stmt.query_map(params![batch.id(), limit], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
        ))
    })?;
    #[allow(clippy::cast_precision_loss)] // rowids stay far below 2^53
    for row in rows {
        let (entity, id, field, old, new, title, list, tag) = row?;
        sample.push(match entity.as_str() {
            "track_tag" => RecipeChange::Tag {
                track_id: id as f64,
                title,
                tag: tag.unwrap_or_default(),
                added: new == "true",
            },
            "playlist" => {
                let len = |v: &str| {
                    serde_json::from_str::<Json>(v)
                        .ok()
                        .and_then(|j| j.as_array().map(Vec::len))
                        .unwrap_or(0)
                };
                RecipeChange::Playlist {
                    name: list.unwrap_or_default(),
                    removed: u32::try_from(len(&old).saturating_sub(len(&new))).unwrap_or(0),
                }
            }
            _ => RecipeChange::Field {
                track_id: id as f64,
                title,
                field,
                old: text(&old),
                new: text(&new),
            },
        });
    }
    Ok(RecipePreview {
        changes,
        tracks: u32::try_from(tracks).unwrap_or(u32::MAX),
        sample,
        locked_skipped: 0,
    })
}

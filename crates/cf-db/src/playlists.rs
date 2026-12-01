//! Playlists, folders and smartlists (PL-01/02/06).
//!
//! Every change is one undoable action: the history logs a snapshot of the changed *aspect* of a
//! list (its tracks, name, place in the tree, rules, or deleted state) and undo/redo put the
//! snapshot back after checking nothing changed it since ([`crate::history`]).
//!
//! Deleting moves a list (with its subtree) to "Recently deleted" (`deleted_at`); it is purged for
//! good after [`KEEP_DELETED_MS`] or when the user empties it.

use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;

use crate::{
    Db, DbError, Result,
    history::Batch,
    smart::{SmartRules, compile_rules},
};

pub const PLAYLIST_LABEL: &str = "history.playlist";
/// How long a deleted list stays in "Recently deleted".
pub const KEEP_DELETED_MS: i64 = 30 * 86_400_000;
/// Most tracks in one playlist (duplicates included).
pub const MAX_ENTRIES: usize = 100_000;
const MAX_NAME: usize = 128;
const MAX_LISTS: i64 = 10_000;
const MAX_DEPTH: usize = 32;

/// Ids of the playlists in the subtree of `?` (itself included), not deleted. `?` is the only
/// parameter. `UNION` (not `UNION ALL`) stops on a corrupt cyclic tree.
pub(crate) const SUBTREE_PLAYLISTS: &str = "WITH RECURSIVE sub(id) AS (SELECT ? UNION \
     SELECT p.id FROM playlist p JOIN sub ON p.parent_id = sub.id WHERE p.deleted_at IS NULL) \
     SELECT id FROM sub";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    Folder,
    Playlist,
    Smart,
}

impl ListKind {
    fn sql(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Playlist => "playlist",
            Self::Smart => "smart",
        }
    }

    fn from_sql(s: &str) -> Option<Self> {
        match s {
            "folder" => Some(Self::Folder),
            "playlist" => Some(Self::Playlist),
            "smart" => Some(Self::Smart),
            _ => None,
        }
    }
}

/// One list in the sidebar tree (flat, in tree order: parent before children, siblings by order).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ListNode {
    pub id: f64,
    pub parent: Option<f64>,
    pub name: String,
    pub kind: ListKind,
    /// Entries of a playlist (duplicates counted); `None` for folders and smartlists.
    pub tracks: Option<u32>,
    /// The same track appears more than once (PL-01 warning).
    pub duplicates: bool,
    /// A smartlist's rules (for the rule chips next to its name, PL-08).
    pub rules: Option<SmartRules>,
}

/// A list in "Recently deleted" (with everything that was inside it).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DeletedList {
    pub id: f64,
    pub name: String,
    pub kind: ListKind,
    pub deleted_at: f64,
    /// Lists inside it (deleted with it).
    pub children: u32,
}

/// The parts of a list the history snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Aspect {
    /// JSON array of track ids in playlist order.
    Tracks,
    /// JSON string.
    Name,
    /// `{"parent": id | null, "index": n}`.
    Place,
    /// Smart rules JSON text, or null.
    Rules,
    /// `deleted_at` (ms) or null.
    Deleted,
}

impl Aspect {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Tracks => "tracks",
            Self::Name => "name",
            Self::Place => "place",
            Self::Rules => "rules",
            Self::Deleted => "deleted",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Self> {
        [
            Self::Tracks,
            Self::Name,
            Self::Place,
            Self::Rules,
            Self::Deleted,
        ]
        .into_iter()
        .find(|a| a.key() == key)
    }
}

fn gone() -> DbError {
    DbError::Conflict("a list in this action no longer exists")
}

/// `(name, parent, smart rules, deleted_at)`.
type ListRow = (String, Option<i64>, Option<String>, Option<i64>);

/// Current value of an aspect (what the history compares against).
pub(crate) fn read_aspect(tx: &Transaction<'_>, id: i64, aspect: Aspect) -> Result<Json> {
    let row: Option<ListRow> = tx
        .prepare_cached(
            "SELECT name, parent_id, smart_rules, deleted_at FROM playlist WHERE id = ?1",
        )?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()?;
    let (name, parent, rules, deleted) = row.ok_or_else(gone)?;
    Ok(match aspect {
        Aspect::Tracks => Json::from(entries(tx, id)?),
        Aspect::Name => Json::String(name),
        Aspect::Place => {
            let siblings = siblings(tx, parent, None)?;
            let index = siblings.iter().position(|&s| s == id).unwrap_or(0);
            serde_json::json!({ "parent": parent, "index": index })
        }
        Aspect::Rules => rules.map_or(Json::Null, Json::String),
        Aspect::Deleted => deleted.map_or(Json::Null, Json::from),
    })
}

/// Puts an aspect back to `value` (undo/redo, or a new change).
pub(crate) fn write_aspect(
    tx: &Transaction<'_>,
    id: i64,
    aspect: Aspect,
    value: &Json,
) -> Result<()> {
    let bad = || DbError::Invalid("bad list value in history");
    match aspect {
        Aspect::Tracks => {
            let ids: Vec<i64> = value
                .as_array()
                .ok_or_else(bad)?
                .iter()
                .map(|v| v.as_i64().ok_or_else(bad))
                .collect::<Result<_>>()?;
            set_entries(tx, id, &ids)?;
        }
        Aspect::Name => {
            let name = value.as_str().ok_or_else(bad)?;
            tx.execute(
                "UPDATE playlist SET name = ?1 WHERE id = ?2",
                params![name, id],
            )?;
        }
        Aspect::Place => {
            let parent = match value.get("parent") {
                Some(Json::Null) | None => None,
                Some(v) => Some(v.as_i64().ok_or_else(bad)?),
            };
            let index = value
                .get("index")
                .and_then(Json::as_u64)
                .and_then(|i| usize::try_from(i).ok())
                .ok_or_else(bad)?;
            // The parent may have changed since (purged and its id reused, or no longer a folder).
            check_parent(tx, Some(id), parent)
                .map_err(|_| DbError::Conflict("the folder of this action changed since"))?;
            place(tx, id, parent, index)?;
        }
        Aspect::Rules => {
            let rules = value.as_str();
            tx.execute(
                "UPDATE playlist SET smart_rules = ?1 WHERE id = ?2",
                params![rules, id],
            )?;
        }
        Aspect::Deleted => match value {
            Json::Null => {
                // Restore the list and what was deleted with it (same timestamp).
                tx.execute(
                    &format!(
                        "UPDATE playlist SET deleted_at = NULL WHERE id IN ({SUBTREE_ALL}) \
                         AND deleted_at = (SELECT deleted_at FROM playlist WHERE id = ?)"
                    ),
                    params![id, id],
                )?;
            }
            v => {
                let at = v.as_i64().ok_or_else(bad)?;
                tx.execute(
                    &format!(
                        "UPDATE playlist SET deleted_at = ?1 WHERE id IN ({SUBTREE_ALL_2}) \
                         AND deleted_at IS NULL"
                    ),
                    params![at, id],
                )?;
            }
        },
    }
    tx.execute(
        "UPDATE playlist SET updated_at = max(updated_at, ?1) WHERE id = ?2",
        params![cf_core::time::now_ms(), id],
    )?;
    Ok(())
}

/// Subtree of `?` including deleted lists (for delete/restore).
const SUBTREE_ALL: &str = "WITH RECURSIVE sub(id) AS (SELECT ? UNION \
     SELECT p.id FROM playlist p JOIN sub ON p.parent_id = sub.id) SELECT id FROM sub";
/// Same, with the root as `?2`.
const SUBTREE_ALL_2: &str = "WITH RECURSIVE sub(id) AS (SELECT ?2 UNION \
     SELECT p.id FROM playlist p JOIN sub ON p.parent_id = sub.id) SELECT id FROM sub";

/// Track ids of a playlist in order.
fn entries(tx: &rusqlite::Connection, id: i64) -> Result<Vec<i64>> {
    let mut stmt = tx.prepare_cached(
        "SELECT track_id FROM playlist_track WHERE playlist_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

fn set_entries(tx: &Transaction<'_>, id: i64, ids: &[i64]) -> Result<()> {
    if ids.len() > MAX_ENTRIES {
        return Err(DbError::Invalid("a playlist holds at most 100,000 tracks"));
    }
    tx.execute("DELETE FROM playlist_track WHERE playlist_id = ?1", [id])?;
    let mut insert = tx.prepare_cached(
        "INSERT INTO playlist_track (playlist_id, track_id, position) VALUES (?1, ?2, ?3)",
    )?;
    for (pos, track) in ids.iter().enumerate() {
        insert
            .execute(params![id, track, i64::try_from(pos).unwrap_or(i64::MAX)])
            .map_err(|e| match e {
                rusqlite::Error::SqliteFailure(f, _)
                    if f.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    DbError::Conflict("a track in this action no longer exists")
                }
                other => other.into(),
            })?;
    }
    Ok(())
}

/// Children of `parent` in order (`except` left out).
fn siblings(
    tx: &rusqlite::Connection,
    parent: Option<i64>,
    except: Option<i64>,
) -> Result<Vec<i64>> {
    let mut stmt = tx.prepare_cached(
        "SELECT id FROM playlist WHERE parent_id IS ?1 AND deleted_at IS NULL AND id IS NOT ?2
         ORDER BY sort_index, id",
    )?;
    let rows = stmt.query_map(params![parent, except], |r| r.get(0))?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

/// Moves `id` under `parent` at `index` among its siblings and renumbers them.
fn place(tx: &Transaction<'_>, id: i64, parent: Option<i64>, index: usize) -> Result<()> {
    let mut order = siblings(tx, parent, Some(id))?;
    order.insert(index.min(order.len()), id);
    tx.execute(
        "UPDATE playlist SET parent_id = ?1 WHERE id = ?2",
        params![parent, id],
    )?;
    let mut renumber = tx.prepare_cached("UPDATE playlist SET sort_index = ?1 WHERE id = ?2")?;
    for (i, sibling) in order.iter().enumerate() {
        renumber.execute(params![i64::try_from(i).unwrap_or(i64::MAX), sibling])?;
    }
    Ok(())
}

fn clean_name(name: &str) -> Result<String> {
    // Control characters and bidi overrides (which can make a name display misleadingly) go.
    let name: String = name
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .collect();
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(DbError::Invalid("names need 1 to 128 characters"));
    }
    Ok(name.to_owned())
}

/// `(kind, deleted)` of a list.
fn kind_of(tx: &rusqlite::Connection, id: i64) -> Result<(ListKind, bool)> {
    let row: Option<(String, Option<i64>)> = tx
        .prepare_cached("SELECT kind, deleted_at FROM playlist WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let (kind, deleted) = row.ok_or(DbError::Invalid("list not found"))?;
    Ok((
        ListKind::from_sql(&kind).ok_or(DbError::Invalid("list not found"))?,
        deleted.is_some(),
    ))
}

/// A live (not deleted) list of the given kind.
fn live(tx: &rusqlite::Connection, id: i64, want: Option<ListKind>) -> Result<ListKind> {
    let (kind, deleted) = kind_of(tx, id)?;
    if deleted {
        return Err(DbError::Invalid("list not found"));
    }
    if want.is_some_and(|w| w != kind) {
        return Err(DbError::Invalid("not possible for this kind of list"));
    }
    Ok(kind)
}

/// Checks that `parent` can hold a list: a live folder, not `id` itself or inside it, and the
/// result stays within the depth limit.
fn check_parent(tx: &rusqlite::Connection, id: Option<i64>, parent: Option<i64>) -> Result<()> {
    let Some(mut cursor) = parent else {
        return Ok(());
    };
    live(tx, cursor, Some(ListKind::Folder))?;
    let mut depth = 1;
    loop {
        if Some(cursor) == id {
            return Err(DbError::Invalid("a folder can't go inside itself"));
        }
        let up: Option<i64> = tx
            .prepare_cached("SELECT parent_id FROM playlist WHERE id = ?1")?
            .query_row([cursor], |r| r.get(0))?;
        match up {
            None => break,
            Some(next) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(DbError::Invalid("folders are nested too deeply"));
                }
                cursor = next;
            }
        }
    }
    Ok(())
}

impl Db {
    /// Live lists in tree order.
    pub fn lists(&self) -> Result<Vec<ListNode>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT p.id, p.parent_id, p.name, p.kind, c.n, c.n - c.distinct_n, p.smart_rules
                 FROM playlist p
                 LEFT JOIN (SELECT playlist_id, count(*) AS n, count(DISTINCT track_id) AS distinct_n
                            FROM playlist_track GROUP BY playlist_id) c ON c.playlist_id = p.id
                 WHERE p.deleted_at IS NULL
                 ORDER BY p.sort_index, p.id",
            )?;
            #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
            let rows = stmt.query_map([], |r| {
                let kind: String = r.get(3)?;
                let n: Option<i64> = r.get(4)?;
                let dupes: Option<i64> = r.get(5)?;
                let rules: Option<String> = r.get(6)?;
                Ok((
                    (r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?),
                    r.get::<_, String>(2)?,
                    kind,
                    n,
                    dupes,
                    rules,
                ))
            })?;
            let mut all = Vec::new();
            for row in rows {
                let ((id, parent), name, kind, n, dupes, rules) = row?;
                let Some(kind) = ListKind::from_sql(&kind) else {
                    continue;
                };
                let node = ListNode {
                    id: 0.0,
                    parent: None,
                    name,
                    kind,
                    tracks: (kind == ListKind::Playlist)
                        .then(|| u32::try_from(n.unwrap_or(0)).unwrap_or(u32::MAX)),
                    duplicates: dupes.unwrap_or(0) > 0,
                    rules: (kind == ListKind::Smart)
                        .then(|| rules.and_then(|j| serde_json::from_str(&j).ok()))
                        .flatten(),
                };
                all.push((id, parent, node));
            }
            Ok(tree_order(all))
        })
    }

    /// Creates a list; returns its id. Undo moves it to "Recently deleted".
    pub fn create_list(
        &self,
        parent: Option<i64>,
        name: &str,
        kind: ListKind,
        now_ms: i64,
    ) -> Result<i64> {
        let name = clean_name(name)?;
        self.write(|tx| {
            let count: i64 = tx.query_row("SELECT count(*) FROM playlist", [], |r| r.get(0))?;
            if count >= MAX_LISTS {
                return Err(DbError::Invalid("too many lists"));
            }
            check_parent(tx, None, parent)?;
            let rules = (kind == ListKind::Smart).then(|| {
                r#"{"match":"all","rules":[]}"#.to_owned()
            });
            tx.execute(
                "INSERT INTO playlist (parent_id, name, kind, sort_index, smart_rules, created_at, updated_at)
                 VALUES (?1, ?2, ?3, (SELECT coalesce(max(sort_index), -1) + 1 FROM playlist
                                      WHERE parent_id IS ?1), ?4, ?5, ?5)",
                params![parent, name, kind.sql(), rules, now_ms],
            )?;
            let id = tx.last_insert_rowid();
            let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
            // Logged as "restored from deleted": undoing the creation deletes it.
            batch.log_list(tx, id, Aspect::Deleted, &Json::from(now_ms), &Json::Null)?;
            Ok(id)
        })
    }

    pub fn rename_list(&self, id: i64, name: &str, now_ms: i64) -> Result<()> {
        let name = clean_name(name)?;
        self.write(|tx| {
            live(tx, id, None)?;
            change(tx, id, Aspect::Name, &Json::String(name), now_ms).map(|_| ())
        })
    }

    /// Moves a list into `parent` (a folder, or the top level) at `index` among its children.
    pub fn move_list(&self, id: i64, parent: Option<i64>, index: u32, now_ms: i64) -> Result<()> {
        self.write(|tx| {
            live(tx, id, None)?;
            check_parent(tx, Some(id), parent)?;
            let value = serde_json::json!({ "parent": parent, "index": index });
            change(tx, id, Aspect::Place, &value, now_ms).map(|_| ())
        })
    }

    /// Moves a list (and everything in it) to "Recently deleted".
    pub fn delete_list(&self, id: i64, now_ms: i64) -> Result<()> {
        self.write(|tx| {
            live(tx, id, None)?;
            change(tx, id, Aspect::Deleted, &Json::from(now_ms), now_ms).map(|_| ())
        })
    }

    /// Moves every empty playlist (not folders or smartlists) to "Recently deleted" as one
    /// undoable action (LIB-15). Returns how many were moved.
    pub fn delete_empty_playlists(&self, now_ms: i64) -> Result<usize> {
        self.write(|tx| {
            let ids = {
                let mut stmt = tx.prepare_cached(
                    "SELECT p.id FROM playlist p
                     WHERE p.kind = 'playlist' AND p.deleted_at IS NULL
                       AND NOT EXISTS (SELECT 1 FROM playlist_track pt WHERE pt.playlist_id = p.id)",
                )?;
                stmt.query_map([], |r| r.get::<_, i64>(0))?
                    .collect::<std::result::Result<Vec<_>, _>>()?
            };
            if ids.is_empty() {
                return Ok(0);
            }
            let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
            for id in &ids {
                batch.set_list(tx, *id, Aspect::Deleted, &Json::from(now_ms))?;
            }
            Ok(ids.len())
        })
    }

    /// Brings a list back from "Recently deleted" (to the top level if its folder is gone).
    pub fn restore_list(&self, id: i64, now_ms: i64) -> Result<()> {
        self.write(|tx| {
            let (_, deleted) = kind_of(tx, id)?;
            if !deleted {
                return Ok(());
            }
            let parent: Option<i64> =
                tx.query_row("SELECT parent_id FROM playlist WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
            let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
            batch.set_list(tx, id, Aspect::Deleted, &Json::Null)?;
            let parent_live = match parent {
                None => true,
                Some(p) => matches!(kind_of(tx, p), Ok((_, false))),
            };
            if !parent_live {
                let top = siblings(tx, None, Some(id))?.len();
                batch.set_list(
                    tx,
                    id,
                    Aspect::Place,
                    &serde_json::json!({ "parent": null, "index": top }),
                )?;
            }
            Ok(())
        })
    }

    /// Lists in "Recently deleted": the top of each deleted subtree, newest first.
    pub fn deleted_lists(&self) -> Result<Vec<DeletedList>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT p.id, p.name, p.kind, p.deleted_at,
                        (SELECT count(*) FROM playlist c WHERE c.deleted_at = p.deleted_at
                         AND c.id <> p.id)
                 FROM playlist p LEFT JOIN playlist parent ON parent.id = p.parent_id
                 WHERE p.deleted_at IS NOT NULL
                   AND (parent.id IS NULL OR parent.deleted_at IS NOT p.deleted_at)
                 ORDER BY p.deleted_at DESC, p.id",
            )?;
            #[allow(clippy::cast_precision_loss)] // ids and ms stay far below 2^53
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)? as f64,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)? as f64,
                    r.get::<_, i64>(4)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in rows {
                let (id, name, kind, deleted_at, children) = row?;
                if let Some(kind) = ListKind::from_sql(&kind) {
                    out.push(DeletedList {
                        id,
                        name,
                        kind,
                        deleted_at,
                        children: u32::try_from(children).unwrap_or(u32::MAX),
                    });
                }
            }
            Ok(out)
        })
    }

    /// Deletes for good the lists deleted before `before_ms` (all of them with `None`), with
    /// their entries. Not undoable: their history entries go too (ids can be reused).
    pub fn purge_deleted(&self, before_ms: Option<i64>) -> Result<usize> {
        self.write(|tx| {
            let ids: Vec<i64> = tx
                .prepare(
                    "SELECT id FROM playlist WHERE deleted_at IS NOT NULL AND deleted_at < ?1",
                )?
                .query_map([before_ms.unwrap_or(i64::MAX)], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            if ids.is_empty() {
                return Ok(0);
            }
            let json = serde_json::to_string(&ids)?;
            // Live lists inside a purged folder move to the top level.
            tx.execute(
                "UPDATE playlist SET parent_id = NULL WHERE deleted_at IS NULL
                 AND parent_id IN (SELECT value FROM json_each(?1))",
                [&json],
            )?;
            // Children before parents (parent_id has no cascade).
            tx.execute(
                "UPDATE playlist SET parent_id = NULL WHERE id IN (SELECT value FROM json_each(?1))",
                [&json],
            )?;
            tx.execute(
                "DELETE FROM playlist WHERE id IN (SELECT value FROM json_each(?1))",
                [&json],
            )?;
            crate::history::forget_entities(tx, "playlist", &json)?;
            Ok(ids.len())
        })
    }

    /// Copies a playlist or smartlist next to it under `name`. Returns the new id.
    pub fn duplicate_list(&self, id: i64, name: &str, now_ms: i64) -> Result<i64> {
        let name = clean_name(name)?;
        self.write(|tx| {
            let kind = live(tx, id, None)?;
            if kind == ListKind::Folder {
                return Err(DbError::Invalid("folders can't be duplicated"));
            }
            let (parent, rules): (Option<i64>, Option<String>) = tx.query_row(
                "SELECT parent_id, smart_rules FROM playlist WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            tx.execute(
                "INSERT INTO playlist (parent_id, name, kind, sort_index, smart_rules, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 0, ?4, ?5, ?5)",
                params![parent, name, kind.sql(), rules, now_ms],
            )?;
            let copy = tx.last_insert_rowid();
            let index = siblings(tx, parent, Some(copy))?
                .iter()
                .position(|&s| s == id)
                .map_or(0, |i| i + 1);
            place(tx, copy, parent, index)?;
            let tracks = entries(tx, id)?;
            set_entries(tx, copy, &tracks)?;
            let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
            batch.log_list(tx, copy, Aspect::Deleted, &Json::from(now_ms), &Json::Null)?;
            Ok(copy)
        })
    }

    /// Copies a smartlist's current tracks into a new normal playlist next to it ("Duplicate as
    /// playlist"). Returns the new id.
    pub fn freeze_list(&self, id: i64, name: &str, now_ms: i64) -> Result<i64> {
        let name = clean_name(name)?;
        self.write(|tx| {
            live(tx, id, Some(ListKind::Smart))?;
            let (sql, params) =
                crate::smart::compile_list(tx, id, &mut crate::smart::Compile::new(None))?;
            let tracks: Vec<i64> = tx
                .prepare(&format!(
                    "SELECT t.id FROM track t WHERE ({sql}) AND {live} ORDER BY t.id LIMIT ?",
                    live = crate::query::LIVE_SQL
                ))?
                .query_map(
                    rusqlite::params_from_iter(params.into_iter().chain([
                        rusqlite::types::Value::Integer(
                            i64::try_from(MAX_ENTRIES).unwrap_or(i64::MAX),
                        ),
                    ])),
                    |r| r.get(0),
                )?
                .collect::<std::result::Result<_, _>>()?;
            let parent: Option<i64> =
                tx.query_row("SELECT parent_id FROM playlist WHERE id = ?1", [id], |r| {
                    r.get(0)
                })?;
            tx.execute(
                "INSERT INTO playlist (parent_id, name, kind, sort_index, created_at, updated_at)
                 VALUES (?1, ?2, 'playlist', 0, ?3, ?3)",
                params![parent, name, now_ms],
            )?;
            let copy = tx.last_insert_rowid();
            let index = siblings(tx, parent, Some(copy))?
                .iter()
                .position(|&s| s == id)
                .map_or(0, |i| i + 1);
            place(tx, copy, parent, index)?;
            set_entries(tx, copy, &tracks)?;
            let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
            batch.log_list(tx, copy, Aspect::Deleted, &Json::from(now_ms), &Json::Null)?;
            Ok(copy)
        })
    }

    /// Which of `tracks` are already in the playlist (to ask "skip or add again", PL-13).
    pub fn tracks_in_list(&self, id: i64, tracks: &[i64]) -> Result<Vec<i64>> {
        if tracks.len() > MAX_ENTRIES {
            return Err(DbError::Invalid("a playlist holds at most 100,000 tracks"));
        }
        let json = serde_json::to_string(tracks)?;
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT track_id FROM playlist_track WHERE playlist_id = ?1
                 AND track_id IN (SELECT value FROM json_each(?2))",
            )?;
            let rows = stmt.query_map(params![id, json], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Track ids of a playlist in order.
    pub fn list_entries(&self, id: i64) -> Result<Vec<i64>> {
        self.read(|conn| entries(conn, id))
    }

    /// Adds tracks to a playlist, before position `at` (end when `None`). Returns how many.
    pub fn add_to_list(
        &self,
        id: i64,
        tracks: &[i64],
        at: Option<u32>,
        now_ms: i64,
    ) -> Result<usize> {
        self.write(|tx| {
            live(tx, id, Some(ListKind::Playlist))?;
            let mut list = entries(tx, id)?;
            if list.len() + tracks.len() > MAX_ENTRIES {
                return Err(DbError::Invalid("a playlist holds at most 100,000 tracks"));
            }
            let at = at.map_or(list.len(), |a| (a as usize).min(list.len()));
            list.splice(at..at, tracks.iter().copied());
            change(tx, id, Aspect::Tracks, &Json::from(list), now_ms)?;
            Ok(tracks.len())
        })
    }

    /// Removes the entries at `positions`. Returns how many.
    pub fn remove_from_list(&self, id: i64, positions: &[u32], now_ms: i64) -> Result<usize> {
        self.write(|tx| {
            live(tx, id, Some(ListKind::Playlist))?;
            let list = entries(tx, id)?;
            let drop: std::collections::HashSet<usize> =
                positions.iter().map(|&p| p as usize).collect();
            let kept: Vec<i64> = list
                .iter()
                .enumerate()
                .filter(|(i, _)| !drop.contains(i))
                .map(|(_, &t)| t)
                .collect();
            let removed = list.len() - kept.len();
            change(tx, id, Aspect::Tracks, &Json::from(kept), now_ms)?;
            Ok(removed)
        })
    }

    /// Moves the entries at `positions` (kept in their order) to before position `before` of the
    /// current list (`before` = length: to the end).
    pub fn move_in_list(&self, id: i64, positions: &[u32], before: u32, now_ms: i64) -> Result<()> {
        self.write(|tx| {
            live(tx, id, Some(ListKind::Playlist))?;
            let list = entries(tx, id)?;
            let moving: std::collections::BTreeSet<usize> = positions
                .iter()
                .map(|&p| p as usize)
                .filter(|&p| p < list.len())
                .collect();
            let before = (before as usize).min(list.len());
            let shift = moving.iter().filter(|&&p| p < before).count();
            let picked: Vec<i64> = moving.iter().map(|&p| list[p]).collect();
            let mut rest: Vec<i64> = list
                .iter()
                .enumerate()
                .filter(|(i, _)| !moving.contains(i))
                .map(|(_, &t)| t)
                .collect();
            let at = (before - shift).min(rest.len());
            rest.splice(at..at, picked);
            change(tx, id, Aspect::Tracks, &Json::from(rest), now_ms).map(|_| ())
        })
    }

    /// Keeps the first occurrence of each track. Returns how many entries were removed.
    pub fn dedupe_list(&self, id: i64, now_ms: i64) -> Result<usize> {
        self.write(|tx| {
            live(tx, id, Some(ListKind::Playlist))?;
            let list = entries(tx, id)?;
            let mut seen = std::collections::HashSet::new();
            let kept: Vec<i64> = list.iter().copied().filter(|t| seen.insert(*t)).collect();
            let removed = list.len() - kept.len();
            change(tx, id, Aspect::Tracks, &Json::from(kept), now_ms)?;
            Ok(removed)
        })
    }

    /// Smartlist rules (an empty "match all" set for a new one).
    pub fn list_rules(&self, id: i64) -> Result<SmartRules> {
        self.read(|conn| {
            live(conn, id, Some(ListKind::Smart))?;
            let raw: Option<String> = conn.query_row(
                "SELECT smart_rules FROM playlist WHERE id = ?1",
                [id],
                |r| r.get(0),
            )?;
            Ok(raw
                .and_then(|j| serde_json::from_str(&j).ok())
                .unwrap_or(SmartRules {
                    matching: crate::smart::Match::All,
                    rules: Vec::new(),
                    limit: None,
                }))
        })
    }

    /// Saves smartlist rules after checking them (fields, values, references, no cycles).
    pub fn set_list_rules(&self, id: i64, rules: &SmartRules, now_ms: i64) -> Result<()> {
        crate::smart::validate(rules)?;
        let json = serde_json::to_string(rules)?;
        self.write(|tx| {
            live(tx, id, Some(ListKind::Smart))?;
            compile_rules(tx, rules, &mut crate::smart::Compile::new(Some(id)))?;
            change(tx, id, Aspect::Rules, &Json::String(json), now_ms).map(|_| ())
        })
    }

    /// Creates (`id = None`, inside `parent`) or updates a smartlist's name and rules as **one**
    /// undoable action. Returns its id.
    pub fn save_smart(
        &self,
        id: Option<i64>,
        parent: Option<i64>,
        name: &str,
        rules: &SmartRules,
        now_ms: i64,
    ) -> Result<i64> {
        let name = clean_name(name)?;
        crate::smart::validate(rules)?;
        let json = serde_json::to_string(rules)?;
        self.write(|tx| match id {
            None => {
                let id = insert_list(tx, parent, &name, ListKind::Smart, Some(&json), now_ms)?;
                // References and cycles are checked against the saved list (rolled back on error).
                compile_rules(tx, rules, &mut crate::smart::Compile::new(Some(id)))?;
                let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
                batch.log_list(tx, id, Aspect::Deleted, &Json::from(now_ms), &Json::Null)?;
                Ok(id)
            }
            Some(id) => {
                live(tx, id, Some(ListKind::Smart))?;
                compile_rules(tx, rules, &mut crate::smart::Compile::new(Some(id)))?;
                let wanted = [
                    (Aspect::Name, Json::String(name.clone())),
                    (Aspect::Rules, Json::String(json.clone())),
                ];
                let mut changed = Vec::new();
                for (aspect, value) in wanted {
                    if read_aspect(tx, id, aspect)? != value {
                        changed.push((aspect, value));
                    }
                }
                if !changed.is_empty() {
                    let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
                    for (aspect, value) in &changed {
                        batch.set_list(tx, id, *aspect, value)?;
                    }
                }
                Ok(id)
            }
        })
    }

    /// Creates a playlist already holding `tracks` (e.g. "new playlist from the selection"), as one
    /// undoable action. Returns its id.
    pub fn create_playlist_with(
        &self,
        parent: Option<i64>,
        name: &str,
        tracks: &[i64],
        now_ms: i64,
    ) -> Result<i64> {
        let name = clean_name(name)?;
        if tracks.len() > MAX_ENTRIES {
            return Err(DbError::Invalid("a playlist holds at most 100,000 tracks"));
        }
        self.write(|tx| {
            let id = insert_list(tx, parent, &name, ListKind::Playlist, None, now_ms)?;
            set_entries(tx, id, tracks)?;
            let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
            batch.log_list(tx, id, Aspect::Deleted, &Json::from(now_ms), &Json::Null)?;
            Ok(id)
        })
    }

    /// How many tracks a rule set matches right now (editor preview; nothing saved).
    pub fn count_rules(&self, id: Option<i64>, rules: &SmartRules) -> Result<u32> {
        self.read(|conn| {
            let (cond, params) = compile_rules(conn, rules, &mut crate::smart::Compile::new(id))?;
            let n: i64 = conn
                .prepare(&format!(
                    "SELECT count(*) FROM track t WHERE ({cond}) AND {live}",
                    live = crate::query::LIVE_SQL
                ))?
                .query_row(rusqlite::params_from_iter(params), |r| r.get(0))?;
            Ok(u32::try_from(n).unwrap_or(u32::MAX))
        })
    }
}

/// Inserts a list at the end of `parent` after the count and parent checks; returns its id.
fn insert_list(
    tx: &Transaction<'_>,
    parent: Option<i64>,
    name: &str,
    kind: ListKind,
    rules: Option<&str>,
    now_ms: i64,
) -> Result<i64> {
    let count: i64 = tx.query_row("SELECT count(*) FROM playlist", [], |r| r.get(0))?;
    if count >= MAX_LISTS {
        return Err(DbError::Invalid("too many lists"));
    }
    check_parent(tx, None, parent)?;
    tx.execute(
        "INSERT INTO playlist (parent_id, name, kind, sort_index, smart_rules, created_at, updated_at)
         VALUES (?1, ?2, ?3, (SELECT coalesce(max(sort_index), -1) + 1 FROM playlist
                              WHERE parent_id IS ?1), ?4, ?5, ?5)",
        params![parent, name, kind.sql(), rules, now_ms],
    )?;
    Ok(tx.last_insert_rowid())
}

/// One change as its own undoable action; no history entry when nothing changes.
fn change(
    tx: &Transaction<'_>,
    id: i64,
    aspect: Aspect,
    value: &Json,
    now_ms: i64,
) -> Result<bool> {
    if read_aspect(tx, id, aspect)? == *value {
        return Ok(false);
    }
    let batch = Batch::begin(tx, PLAYLIST_LABEL, now_ms)?;
    batch.set_list(tx, id, aspect, value)
}

/// `(id, parent, node)` sorted by sibling order → parents before children, siblings in order.
/// A parent that isn't live puts the list at the top level.
fn tree_order(all: Vec<(i64, Option<i64>, ListNode)>) -> Vec<ListNode> {
    use std::collections::{HashMap, HashSet};
    let ids: HashSet<i64> = all.iter().map(|(id, _, _)| *id).collect();
    let mut children: HashMap<Option<i64>, Vec<(i64, ListNode)>> = HashMap::new();
    for (id, parent, node) in all {
        let parent = parent.filter(|p| ids.contains(p));
        children.entry(parent).or_default().push((id, node));
    }
    let mut out = Vec::new();
    let mut stack: Vec<(i64, Option<i64>, ListNode)> = children
        .remove(&None)
        .unwrap_or_default()
        .into_iter()
        .rev()
        .map(|(id, node)| (id, None, node))
        .collect();
    while let Some((id, parent, mut node)) = stack.pop() {
        #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
        {
            node.id = id as f64;
            node.parent = parent.map(|p| p as f64);
        }
        out.push(node);
        if let Some(kids) = children.remove(&Some(id)) {
            stack.extend(kids.into_iter().rev().map(|(kid, n)| (kid, Some(id), n)));
        }
    }
    out
}

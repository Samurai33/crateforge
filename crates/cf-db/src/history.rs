//! Undo/redo for every edit (LIB-12, SAFE-04).
//!
//! A user action or mutating job opens one **batch**; each field change inside it is logged with
//! its old and new value. Undo replays old values of the latest active batch in reverse order;
//! redo replays new values of the most recently undone one. Starting a new batch discards the
//! redo stack, like every editor.
//!
//! Column names come only from [`TrackField`] (a closed enum), never from user input, so the
//! dynamic `UPDATE` below cannot be steered into SQL injection (SECURITY.md §4).

use rusqlite::{OptionalExtension, Transaction, params, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;

use crate::{
    Db, DbError, Result,
    playlists::{Aspect, read_aspect, write_aspect},
};

/// Track columns that edits, fixes and merges may change. `Path` and `Missing` exist for the
/// undo log of Relocate only: an IPC command that takes a `TrackField` from the webview must refuse
/// them (paths never come from the UI; SECURITY.md §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrackField {
    Title,
    Artist,
    Remixer,
    Album,
    AlbumArtist,
    Label,
    Genre,
    Composer,
    Grouping,
    Comment,
    Year,
    TrackNo,
    DiscNo,
    Bpm,
    KeyCamelot,
    KeyOpen,
    KeyMusical,
    Energy,
    Rating,
    Color,
    /// File location. Changed only by Relocate (LIB-08), never by tag edits.
    Path,
    /// `0`/`1`: file not found at the last check (LIB-08).
    Missing,
    /// `0`/`1`: listed in Incoming (edit recipe "mark Incoming", TAG-10).
    Incoming,
    /// Epoch ms (edit recipe "date added from file", TAG-10). Never null.
    DateAdded,
    /// Epoch ms the track was archived at, null = live (LIB-16, duplicate merge).
    DateArchived,
    /// Summed by a duplicate merge (DD-08).
    PlayCount,
    /// LIB-17 extra field.
    Mix,
    /// LIB-17 extra field.
    Producer,
    /// LIB-17 extra field.
    Lyricist,
    /// LIB-17 extra field.
    Publisher,
    /// LIB-17 extra field.
    Comment2,
    /// LIB-17 extra field.
    Extra1,
    /// LIB-17 extra field.
    Extra2,
    /// LIB-17 extra field (1..=10).
    Danceability,
    /// LIB-17 extra field (1..=10).
    Popularity,
    /// LIB-17 extra field (1..=10).
    Happiness,
    /// File duration, re-read by Reload tags (LIB-19).
    DurationMs,
}

impl TrackField {
    /// Whether the user can lock this field (SAFE-08): tag metadata only. Location, flags,
    /// dates, play count and duration belong to other features (relocate, archive, merge, rescan).
    pub fn is_lockable(self) -> bool {
        !matches!(
            self,
            Self::Path
                | Self::Missing
                | Self::Incoming
                | Self::DateAdded
                | Self::DateArchived
                | Self::PlayCount
                | Self::DurationMs
        )
    }

    /// The SQL column. `&'static str` from a closed set: safe to interpolate.
    pub fn column(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Remixer => "remixer",
            Self::Album => "album",
            Self::AlbumArtist => "album_artist",
            Self::Label => "label",
            Self::Genre => "genre",
            Self::Composer => "composer",
            Self::Grouping => "grouping",
            Self::Comment => "comment",
            Self::Year => "year",
            Self::TrackNo => "track_no",
            Self::DiscNo => "disc_no",
            Self::Bpm => "bpm",
            Self::KeyCamelot => "key_camelot",
            Self::KeyOpen => "key_open",
            Self::KeyMusical => "key_musical",
            Self::Energy => "energy",
            Self::Rating => "rating",
            Self::Color => "color",
            Self::Path => "path",
            Self::Missing => "missing",
            Self::Incoming => "incoming",
            Self::DateAdded => "date_added",
            Self::DateArchived => "date_archived",
            Self::PlayCount => "play_count",
            Self::Mix => "mix",
            Self::Producer => "producer",
            Self::Lyricist => "lyricist",
            Self::Publisher => "publisher",
            Self::Comment2 => "comment2",
            Self::Extra1 => "extra1",
            Self::Extra2 => "extra2",
            Self::Danceability => "danceability",
            Self::Popularity => "popularity",
            Self::Happiness => "happiness",
            Self::DurationMs => "duration_ms",
        }
    }

    /// The field for a column name (`None` = not a tracked column).
    pub fn from_column(column: &str) -> Option<Self> {
        ALL_FIELDS.iter().copied().find(|f| f.column() == column)
    }

    /// The field whose lock governs this one: the three key notations share one lock.
    #[must_use]
    pub fn lock_key(self) -> Self {
        match self {
            Self::KeyOpen | Self::KeyMusical => Self::KeyCamelot,
            other => other,
        }
    }

    /// Whether provenance and locks apply (not file location, flags or the missing marker).
    fn has_provenance(self) -> bool {
        !matches!(self, Self::Path | Self::Missing | Self::Incoming)
    }
}

/// Who wrote a field (SAFE-08). Stored as the lowercase string of the `field_meta` CHECK.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FieldSource {
    #[default]
    Unknown,
    User,
    File,
    Import,
    Fix,
    Analyzer,
    Mik,
    Lookup,
}

impl FieldSource {
    /// The stored string.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::User => "user",
            Self::File => "file",
            Self::Import => "import",
            Self::Fix => "fix",
            Self::Analyzer => "analyzer",
            Self::Mik => "mik",
            Self::Lookup => "lookup",
        }
    }

    /// Parses a stored string (`None` for anything outside the closed set).
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "unknown" => Self::Unknown,
            "user" => Self::User,
            "file" => Self::File,
            "import" => Self::Import,
            "fix" => Self::Fix,
            "analyzer" => Self::Analyzer,
            "mik" => Self::Mik,
            "lookup" => Self::Lookup,
            _ => return None,
        })
    }
}

/// Whether a batch skips locked fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockPolicy {
    /// Locked fields are skipped and reported ([`Written::Locked`]).
    Respect,
    /// A direct edit of the user: locked fields are written.
    Override,
}

/// Outcome of [`Batch::set_track_field`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Changed,
    /// The value was already there.
    Unchanged,
    /// Skipped because the field is locked.
    Locked,
}

/// Is `field` of the track locked? (Key notations share the lock of the Camelot field.)
pub(crate) fn is_locked(tx: &Transaction<'_>, track_id: i64, field: TrackField) -> Result<bool> {
    if !field.has_provenance() {
        return Ok(false);
    }
    Ok(tx
        .prepare_cached(
            "SELECT 1 FROM field_meta WHERE track_id = ?1 AND field = ?2 AND locked = 1",
        )?
        .exists(params![track_id, field.lock_key().column()])?)
}

/// Records `source` as the last writer of a field, keeping its lock.
pub(crate) fn record_source(
    tx: &Transaction<'_>,
    track_id: i64,
    field: TrackField,
    source: FieldSource,
    now_ms: i64,
) -> Result<()> {
    if !field.has_provenance() {
        return Ok(());
    }
    tx.prepare_cached(
        "INSERT INTO field_meta (track_id, field, source, locked, at) VALUES (?1, ?2, ?3, 0, ?4)
         ON CONFLICT(track_id, field) DO UPDATE SET source = excluded.source, at = excluded.at",
    )?
    .execute(params![
        track_id,
        field.lock_key().column(),
        source.as_str(),
        now_ms
    ])?;
    Ok(())
}

const ALL_FIELDS: &[TrackField] = &[
    TrackField::Title,
    TrackField::Artist,
    TrackField::Remixer,
    TrackField::Album,
    TrackField::AlbumArtist,
    TrackField::Label,
    TrackField::Genre,
    TrackField::Composer,
    TrackField::Grouping,
    TrackField::Comment,
    TrackField::Year,
    TrackField::TrackNo,
    TrackField::DiscNo,
    TrackField::Bpm,
    TrackField::KeyCamelot,
    TrackField::KeyOpen,
    TrackField::KeyMusical,
    TrackField::Energy,
    TrackField::Rating,
    TrackField::Color,
    TrackField::Path,
    TrackField::Missing,
    TrackField::Incoming,
    TrackField::DateAdded,
    TrackField::DateArchived,
    TrackField::PlayCount,
    TrackField::Mix,
    TrackField::Producer,
    TrackField::Lyricist,
    TrackField::Publisher,
    TrackField::Comment2,
    TrackField::Extra1,
    TrackField::Extra2,
    TrackField::Danceability,
    TrackField::Popularity,
    TrackField::Happiness,
    TrackField::DurationMs,
];

/// One entry of the History panel.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BatchSummary {
    /// Batch id (fits in JS numbers: SQLite rowids here stay far below 2^53).
    pub id: f64,
    /// i18n key of the action, e.g. `history.smartFix`.
    pub label: String,
    /// UTC epoch ms.
    pub at: f64,
    pub changes: u32,
    pub undone: bool,
}

/// Handle to an open batch inside a write transaction.
#[derive(Debug, Clone, Copy)]
pub struct Batch {
    id: i64,
    source: FieldSource,
    policy: LockPolicy,
}

impl Batch {
    /// Opens a batch of the user's (source `user`, locks respected) and clears the redo stack.
    pub fn begin(tx: &Transaction<'_>, label: &str, now_ms: i64) -> Result<Self> {
        Self::begin_as(tx, label, now_ms, FieldSource::User, LockPolicy::Respect)
    }

    /// Opens a batch whose field writes are attributed to `source`.
    pub fn begin_as(
        tx: &Transaction<'_>,
        label: &str,
        now_ms: i64,
        source: FieldSource,
        policy: LockPolicy,
    ) -> Result<Self> {
        tx.execute("DELETE FROM edit_batch WHERE undone = 1", [])?;
        tx.execute(
            "INSERT INTO edit_batch (label, at) VALUES (?1, ?2)",
            params![label, now_ms],
        )?;
        Ok(Self {
            id: tx.last_insert_rowid(),
            source,
            policy,
        })
    }

    pub fn id(self) -> i64 {
        self.id
    }

    /// Sets one track field and records the change. Unchanged values are not written; a locked
    /// field is skipped when the batch respects locks.
    pub fn set_track_field(
        self,
        tx: &Transaction<'_>,
        track_id: i64,
        field: TrackField,
        new: &Json,
        now_ms: i64,
    ) -> Result<Written> {
        let undone: bool = tx.query_row(
            "SELECT undone FROM edit_batch WHERE id = ?1",
            [self.id],
            |r| r.get(0),
        )?;
        if undone {
            return Err(DbError::Conflict(
                "batch was undone while it was still being written",
            ));
        }
        let column = field.column();
        let old: SqlValue = tx
            .query_row(
                &format!("SELECT {column} FROM track WHERE id = ?1"),
                [track_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(DbError::Invalid("track not found"))?;
        let old = sql_to_json(old);
        if &old == new {
            return Ok(Written::Unchanged);
        }
        if self.policy == LockPolicy::Respect && is_locked(tx, track_id, field)? {
            return Ok(Written::Locked);
        }
        write_field(tx, track_id, field, new, now_ms)?;
        tx.execute(
            "INSERT INTO edit_log (batch_id, entity, entity_id, field, old, new)
             VALUES (?1, 'track', ?2, ?3, ?4, ?5)",
            params![self.id, track_id, column, old.to_string(), new.to_string()],
        )?;
        record_source(tx, track_id, field, self.source, now_ms)?;
        Ok(Written::Changed)
    }
}

/// `edit_log.entity` of a tag added to / removed from a track (`entity_id` = track,
/// `field` = tag id, values `true`/`false`).
const TRACK_TAG: &str = "track_tag";

fn has_tag(tx: &Transaction<'_>, track_id: i64, tag_id: i64) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM track_tag WHERE track_id = ?1 AND tag_id = ?2")?
        .exists(params![track_id, tag_id])?)
}

fn write_tag(tx: &Transaction<'_>, track_id: i64, tag_id: i64, on: bool) -> Result<()> {
    let sql = if on {
        "INSERT OR IGNORE INTO track_tag (track_id, tag_id) VALUES (?1, ?2)"
    } else {
        "DELETE FROM track_tag WHERE track_id = ?1 AND tag_id = ?2"
    };
    tx.prepare_cached(sql)?
        .execute(params![track_id, tag_id])
        .map_err(|e| match e {
            rusqlite::Error::SqliteFailure(f, _)
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                DbError::Conflict("a track or tag in this action no longer exists")
            }
            other => other.into(),
        })?;
    Ok(())
}

impl Batch {
    /// Records a change the caller already wrote, for an entity outside the closed set above
    /// (`crate::dupes` owns their replay). Values are JSON text.
    pub(crate) fn log_raw(
        self,
        tx: &Transaction<'_>,
        entity: &'static str,
        entity_id: i64,
        field: &str,
        old: &Json,
        new: &Json,
    ) -> Result<()> {
        tx.execute(
            "INSERT INTO edit_log (batch_id, entity, entity_id, field, old, new)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                self.id,
                entity,
                entity_id,
                field,
                old.to_string(),
                new.to_string()
            ],
        )?;
        Ok(())
    }
}

/// `edit_log.entity` of a field lock (`entity_id` = track, `field` = column, values `true`/`false`).
pub(crate) const FIELD_LOCK: &str = "field_lock";

fn write_lock(
    tx: &Transaction<'_>,
    track_id: i64,
    field: TrackField,
    locked: bool,
    now_ms: i64,
) -> Result<()> {
    tx.prepare_cached(
        "INSERT INTO field_meta (track_id, field, source, locked, at)
         VALUES (?1, ?2, 'unknown', ?3, ?4)
         ON CONFLICT(track_id, field) DO UPDATE SET locked = excluded.locked",
    )?
    .execute(params![track_id, field.lock_key().column(), locked, now_ms])
    .map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            DbError::Conflict("a track in this action no longer exists")
        }
        other => other.into(),
    })?;
    Ok(())
}

impl Batch {
    /// Locks or unlocks one field of a track and records it. Returns whether anything changed.
    pub(crate) fn set_field_lock(
        self,
        tx: &Transaction<'_>,
        track_id: i64,
        field: TrackField,
        locked: bool,
        now_ms: i64,
    ) -> Result<bool> {
        if is_locked(tx, track_id, field)? == locked {
            return Ok(false);
        }
        write_lock(tx, track_id, field, locked, now_ms)?;
        self.log_raw(
            tx,
            FIELD_LOCK,
            track_id,
            field.lock_key().column(),
            &Json::Bool(!locked),
            &Json::Bool(locked),
        )?;
        Ok(true)
    }
}

impl Batch {
    /// Adds (`on`) or removes a tag on a track and records it. Returns whether anything changed.
    pub fn set_track_tag(
        self,
        tx: &Transaction<'_>,
        track_id: i64,
        tag_id: i64,
        on: bool,
    ) -> Result<bool> {
        if has_tag(tx, track_id, tag_id)? == on {
            return Ok(false);
        }
        write_tag(tx, track_id, tag_id, on)?;
        tx.execute(
            "INSERT INTO edit_log (batch_id, entity, entity_id, field, old, new)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                self.id,
                TRACK_TAG,
                track_id,
                tag_id.to_string(),
                (!on).to_string(),
                on.to_string()
            ],
        )?;
        Ok(true)
    }
}

/// `edit_log.entity` of a list change (`entity_id` = list, `field` = [`Aspect`] key, values = the
/// aspect's JSON snapshot before/after).
const PLAYLIST: &str = "playlist";

impl Batch {
    /// Sets one aspect of a list and records it. Returns whether anything changed.
    pub(crate) fn set_list(
        self,
        tx: &Transaction<'_>,
        list_id: i64,
        aspect: Aspect,
        new: &Json,
    ) -> Result<bool> {
        let old = read_aspect(tx, list_id, aspect)?;
        if &old == new {
            return Ok(false);
        }
        write_aspect(tx, list_id, aspect, new)?;
        self.log_list(tx, list_id, aspect, &old, new)?;
        Ok(true)
    }

    /// Records a list change made by the caller (e.g. creation: "deleted" → live).
    pub(crate) fn log_list(
        self,
        tx: &Transaction<'_>,
        list_id: i64,
        aspect: Aspect,
        old: &Json,
        new: &Json,
    ) -> Result<()> {
        tx.execute(
            "INSERT INTO edit_log (batch_id, entity, entity_id, field, old, new)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                self.id,
                PLAYLIST,
                list_id,
                aspect.key(),
                old.to_string(),
                new.to_string()
            ],
        )?;
        Ok(())
    }
}

/// Drops history entries of `entity` rows that were deleted for good (`ids_json` = JSON array of
/// ids), and batches left empty: rowids can be reused, so an old entry could hit a new row.
pub(crate) fn forget_entities(
    tx: &Transaction<'_>,
    entity: &'static str,
    ids_json: &str,
) -> Result<()> {
    let affected: Vec<i64> = tx
        .prepare(
            "SELECT DISTINCT batch_id FROM edit_log
             WHERE entity = ?1 AND entity_id IN (SELECT value FROM json_each(?2))",
        )?
        .query_map(params![entity, ids_json], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    tx.execute(
        "DELETE FROM edit_log WHERE entity = ?1 AND entity_id IN (SELECT value FROM json_each(?2))",
        params![entity, ids_json],
    )?;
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

impl Db {
    /// Reverts the latest active batch. Returns it, or `None` if there is nothing to undo.
    pub fn undo(&self, now_ms: i64) -> Result<Option<BatchSummary>> {
        self.write(|tx| {
            let id: Option<i64> =
                tx.query_row("SELECT max(id) FROM edit_batch WHERE undone = 0", [], |r| {
                    r.get(0)
                })?;
            let Some(id) = id else { return Ok(None) };
            let file_ops: i64 = tx.query_row(
                "SELECT count(*) FROM file_ops_log WHERE batch_id = ?1",
                [id],
                |r| r.get(0),
            )?;
            if file_ops > 0 {
                // Until FILE-04 implements file undo, a DB-only undo would desync files and library.
                return Err(DbError::NotUndoable);
            }
            replay(tx, id, Direction::Undo, now_ms)?;
            tx.execute("UPDATE edit_batch SET undone = 1 WHERE id = ?1", [id])?;
            summary(tx, id)
        })
    }

    /// Re-applies the most recently undone batch.
    pub fn redo(&self, now_ms: i64) -> Result<Option<BatchSummary>> {
        self.write(|tx| {
            let id: Option<i64> =
                tx.query_row("SELECT min(id) FROM edit_batch WHERE undone = 1", [], |r| {
                    r.get(0)
                })?;
            let Some(id) = id else { return Ok(None) };
            replay(tx, id, Direction::Redo, now_ms)?;
            tx.execute("UPDATE edit_batch SET undone = 0 WHERE id = ?1", [id])?;
            summary(tx, id)
        })
    }

    /// Most recent batches first.
    pub fn history(&self, limit: u32) -> Result<Vec<BatchSummary>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT b.id, b.label, b.at, b.undone, count(l.id)
                 FROM edit_batch b LEFT JOIN edit_log l ON l.batch_id = b.id
                 GROUP BY b.id ORDER BY b.id DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map([limit.min(500)], row_to_summary)?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Undo,
    Redo,
}

fn replay(tx: &Transaction<'_>, batch_id: i64, dir: Direction, now_ms: i64) -> Result<()> {
    let order = match dir {
        Direction::Undo => "DESC",
        Direction::Redo => "ASC",
    };
    let mut stmt = tx.prepare(&format!(
        "SELECT entity, entity_id, field, old, new FROM edit_log WHERE batch_id = ?1 ORDER BY id {order}"
    ))?;
    let rows = stmt.query_map([batch_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    for row in rows {
        let (entity, track_id, column, old, new) = row?;
        if entity == PLAYLIST {
            let aspect =
                Aspect::from_key(&column).ok_or(DbError::Invalid("unknown list change"))?;
            let (expected, value): (Json, Json) = match dir {
                Direction::Undo => (serde_json::from_str(&new)?, serde_json::from_str(&old)?),
                Direction::Redo => (serde_json::from_str(&old)?, serde_json::from_str(&new)?),
            };
            if read_aspect(tx, track_id, aspect)? != expected {
                return Err(DbError::Conflict("a list was changed after this action"));
            }
            write_aspect(tx, track_id, aspect, &value)?;
            continue;
        }
        if crate::dupes::replay_merge_entity(
            tx,
            &entity,
            track_id,
            &column,
            match dir {
                Direction::Undo => (&new, &old),
                Direction::Redo => (&old, &new),
            },
        )? {
            continue;
        }
        if entity == FIELD_LOCK {
            let (expected, value) = match dir {
                Direction::Undo => (new == "true", old == "true"),
                Direction::Redo => (old == "true", new == "true"),
            };
            let field =
                TrackField::from_column(&column).ok_or(DbError::Invalid("unknown field in log"))?;
            if is_locked(tx, track_id, field)? != expected {
                return Err(DbError::Conflict("a lock was changed after this action"));
            }
            write_lock(tx, track_id, field, value, now_ms)?;
            continue;
        }
        if entity == TRACK_TAG {
            let tag_id: i64 = column
                .parse()
                .map_err(|_| DbError::Invalid("unknown tag in log"))?;
            let (expected, value) = match dir {
                Direction::Undo => (new == "true", old == "true"),
                Direction::Redo => (old == "true", new == "true"),
            };
            if has_tag(tx, track_id, tag_id)? != expected {
                return Err(DbError::Conflict("a tag was changed after this action"));
            }
            write_tag(tx, track_id, tag_id, value)?;
            continue;
        }
        let field =
            TrackField::from_column(&column).ok_or(DbError::Invalid("unknown field in log"))?;
        let (expected, value): (Json, Json) = match dir {
            Direction::Undo => (serde_json::from_str(&new)?, serde_json::from_str(&old)?),
            Direction::Redo => (serde_json::from_str(&old)?, serde_json::from_str(&new)?),
        };
        // Never overwrite a value something else changed after this batch (rescan, import, sync).
        let current: Option<SqlValue> = tx
            .query_row(
                &format!("SELECT {} FROM track WHERE id = ?1", field.column()),
                [track_id],
                |r| r.get(0),
            )
            .optional()?;
        match current {
            None => return Err(DbError::Conflict("a track in this action no longer exists")),
            Some(v) if sql_to_json(v.clone()) != expected => {
                return Err(DbError::Conflict("a value was changed after this action"));
            }
            Some(_) => write_field(tx, track_id, field, &value, now_ms)?,
        }
    }
    Ok(())
}

fn write_field(
    tx: &Transaction<'_>,
    track_id: i64,
    field: TrackField,
    value: &Json,
    now_ms: i64,
) -> Result<()> {
    let column = field.column();
    let changed = tx.execute(
        &format!("UPDATE track SET {column} = ?1, date_modified = ?2 WHERE id = ?3"),
        params![json_to_sql(value)?, now_ms, track_id],
    )?;
    if changed == 1 {
        Ok(())
    } else {
        Err(DbError::Conflict("a track in this action no longer exists"))
    }
}

fn summary(tx: &Transaction<'_>, id: i64) -> Result<Option<BatchSummary>> {
    tx.query_row(
        "SELECT b.id, b.label, b.at, b.undone, count(l.id)
         FROM edit_batch b LEFT JOIN edit_log l ON l.batch_id = b.id WHERE b.id = ?1 GROUP BY b.id",
        [id],
        row_to_summary,
    )
    .optional()
    .map_err(Into::into)
}

#[allow(clippy::cast_precision_loss)] // ids and timestamps are far below 2^53
fn row_to_summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<BatchSummary> {
    Ok(BatchSummary {
        id: r.get::<_, i64>(0)? as f64,
        label: r.get(1)?,
        at: r.get::<_, i64>(2)? as f64,
        undone: r.get::<_, i64>(3)? != 0,
        changes: u32::try_from(r.get::<_, i64>(4)?).unwrap_or(u32::MAX),
    })
}

pub(crate) fn sql_to_json(v: SqlValue) -> Json {
    match v {
        SqlValue::Null | SqlValue::Blob(_) => Json::Null,
        SqlValue::Integer(i) => Json::from(i),
        SqlValue::Real(f) => serde_json::Number::from_f64(f).map_or(Json::Null, Json::Number),
        SqlValue::Text(s) => Json::String(s),
    }
}

fn json_to_sql(v: &Json) -> Result<SqlValue> {
    Ok(match v {
        Json::Null => SqlValue::Null,
        Json::Bool(b) => SqlValue::Integer(i64::from(*b)),
        Json::Number(n) => match n.as_i64() {
            Some(i) => SqlValue::Integer(i),
            None => SqlValue::Real(n.as_f64().ok_or(DbError::Invalid("number out of range"))?),
        },
        Json::String(s) => SqlValue::Text(s.clone()),
        Json::Array(_) | Json::Object(_) => {
            return Err(DbError::Invalid("field values must be scalar"));
        }
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    fn db() -> Db {
        let path = std::env::temp_dir().join(format!("cf-db-history-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        db.write(|tx| {
            tx.execute(
                "INSERT INTO track (id, path, path_lc, title, bpm, date_added, date_modified)
                 VALUES (1, '/m/a.mp3', '/m/a.mp3', 'Old (Original Mix)', 124.0, 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        db
    }

    fn title(db: &Db) -> String {
        db.read(|c| Ok(c.query_row("SELECT title FROM track WHERE id = 1", [], |r| r.get(0))?))
            .unwrap()
    }

    #[test]
    fn undo_redo_roundtrip_and_redo_stack_discard() {
        let db = db();
        db.write(|tx| {
            let b = Batch::begin(tx, "history.smartFix", 1)?;
            b.set_track_field(tx, 1, TrackField::Title, &Json::from("Old"), 1)?;
            b.set_track_field(tx, 1, TrackField::Bpm, &Json::from(128.0), 1)?;
            // unchanged value: not logged
            b.set_track_field(tx, 1, TrackField::Title, &Json::from("Old"), 1)
        })
        .unwrap();
        assert_eq!(title(&db), "Old");
        assert_eq!(db.history(10).unwrap()[0].changes, 2);

        assert!(db.undo(2).unwrap().is_some());
        assert_eq!(title(&db), "Old (Original Mix)");
        assert!(db.undo(2).unwrap().is_none(), "nothing left to undo");

        assert!(db.redo(3).unwrap().is_some());
        assert_eq!(title(&db), "Old");

        db.undo(4).unwrap();
        db.write(|tx| {
            Batch::begin(tx, "history.edit", 5)?.set_track_field(
                tx,
                1,
                TrackField::Title,
                &Json::from("New"),
                5,
            )
        })
        .unwrap();
        assert!(
            db.redo(6).unwrap().is_none(),
            "a new edit discards the redo stack"
        );
        // A value changed outside the batch: undo must refuse instead of overwriting it.
        db.write(|tx| {
            tx.execute("UPDATE track SET title = 'Rescanned' WHERE id = 1", [])?;
            Ok(())
        })
        .unwrap();
        assert!(matches!(db.undo(8), Err(DbError::Conflict(_))));
        assert_eq!(
            title(&db),
            "Rescanned",
            "conflicting undo must not change anything"
        );

        // Batches that touched files can't be undone (yet), and stay intact.
        db.write(|tx| {
            let b = Batch::begin(tx, "history.merge", 9)?;
            tx.execute(
                "INSERT INTO file_ops_log (batch_id, at, op, src, dst) VALUES (?1, 9, 'trash', '/m/x.mp3', NULL)",
                [b.id()],
            )?;
            Ok(())
        })
        .unwrap();
        assert!(matches!(db.undo(10), Err(DbError::NotUndoable)));

        assert!(matches!(
            db.write(|tx| Batch::begin(tx, "x", 7)?.set_track_field(
                tx,
                1,
                TrackField::Title,
                &serde_json::json!({"a": 1}),
                7
            )),
            Err(DbError::Invalid(_))
        ));
    }
}

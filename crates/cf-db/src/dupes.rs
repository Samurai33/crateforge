//! Storage side of Find Duplicates (DD-01..08): hash cache, scan input, keeper facts, the ignore
//! list, Archive (LIB-16) and the merge that moves everything a DJ would miss onto the keeper.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, Transaction, params, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use specta::Type;

use crate::{
    Db, DbError, Result,
    edit::MAX_EDIT_TRACKS,
    history::{Batch, TrackField, sql_to_json},
    playlists::{Aspect, read_aspect},
};

/// Undo label of an archive/unarchive action (i18n key).
pub const ARCHIVE_LABEL: &str = "history.archive";
/// Undo label of a duplicate merge (i18n key).
pub const MERGE_LABEL: &str = "history.mergeDuplicates";

/// 128-bit content hash.
pub type Hash = [u8; 16];

/// `edit_log.entity` of a track's whole cue set (`field` = `cues`, values = JSON array of cues).
const TRACK_CUES: &str = "track_cues";
/// `edit_log.entity` of a play-history entry's track (`entity_id` = session, `field` = position,
/// values = track id).
const HISTORY_ENTRY: &str = "history_entry";
/// `edit_log.entity` of a track's link to a DJ app (`field` = app, values = object or null).
const APP_LINK: &str = "app_link";

/// What the scan engine needs per track. Archived tracks are not scanned.
#[derive(Debug, Clone)]
pub struct DupeRow {
    pub id: i64,
    pub path: String,
    pub file_size: Option<i64>,
    pub file_mtime: Option<i64>,
    pub hash_partial: Option<Hash>,
    pub file_hash: Option<Hash>,
    pub duration_ms: Option<i64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub remixer: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub label: Option<String>,
    pub comment: Option<String>,
    /// Year as text, so the tag matchers treat every field alike.
    pub year: Option<String>,
    pub missing: bool,
}

/// Per-track facts for keeper selection and the review table.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FactsRow {
    pub id: f64,
    pub path: String,
    pub format: Option<String>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub duration_ms: Option<f64>,
    pub cue_count: u32,
    pub has_beatgrid: bool,
    /// Distinct playlists (not in "Recently deleted") holding the track.
    pub playlist_count: u32,
    pub play_count: u32,
    pub date_added: f64,
    pub missing: bool,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub comment: Option<String>,
    pub bpm: Option<f64>,
    pub key_camelot: Option<String>,
    pub file_size: Option<f64>,
}

/// What a merge carries over besides playlists, tags, ratings, play history and app links.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeOptions {
    /// Copy the cues of a duplicate onto a keeper that has none.
    pub copy_cues: bool,
    /// Fill the keeper's empty tag fields from its duplicates.
    pub fill_empty_fields: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeReport {
    pub groups: u32,
    /// Duplicates moved to the Archive.
    pub archived: u32,
    /// Playlist entries of duplicates that moved to the keeper or were dropped (keeper already there).
    pub playlist_entries: u32,
    /// Keeper fields the merge left alone because they are locked (SAFE-08).
    pub locked_skipped: u32,
}

fn hash(v: Option<Vec<u8>>) -> Option<Hash> {
    v.and_then(|b| Hash::try_from(b.as_slice()).ok())
}

fn n(v: i64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

#[allow(clippy::cast_precision_loss)] // ids, sizes and times stay far below 2^53
fn f(v: i64) -> f64 {
    v as f64
}

fn constraint(e: rusqlite::Error) -> DbError {
    match e {
        rusqlite::Error::SqliteFailure(f, _)
            if f.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            DbError::Conflict("a track in this action no longer exists")
        }
        other => other.into(),
    }
}

impl Db {
    /// Every non-archived track, for the scan.
    pub fn dupe_rows(&self) -> Result<Vec<DupeRow>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, path, file_size, file_mtime, hash_partial, file_hash, duration_ms,
                        title, artist, remixer, album, genre, label, comment, CAST(year AS TEXT),
                        missing
                 FROM track WHERE date_archived IS NULL ORDER BY id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(DupeRow {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    file_size: r.get(2)?,
                    file_mtime: r.get(3)?,
                    hash_partial: hash(r.get(4)?),
                    file_hash: hash(r.get(5)?),
                    duration_ms: r.get(6)?,
                    title: r.get(7)?,
                    artist: r.get(8)?,
                    remixer: r.get(9)?,
                    album: r.get(10)?,
                    genre: r.get(11)?,
                    label: r.get(12)?,
                    comment: r.get(13)?,
                    year: r.get(14)?,
                    missing: r.get::<_, i64>(15)? != 0,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Stores computed hashes (a cache: no history entry, `date_modified` untouched). Each entry
    /// carries the `(size, mtime)` the file had when hashed and is written only if the row still
    /// has them (a concurrent import may have changed the file). A `None` hash keeps what is stored.
    #[allow(clippy::type_complexity)] // one-off tuple, named in the doc above
    pub fn set_hashes(
        &self,
        hashes: &[(i64, Option<i64>, Option<i64>, Option<Hash>, Option<Hash>)],
    ) -> Result<()> {
        self.write(|tx| {
            let mut stmt = tx.prepare_cached(
                "UPDATE track SET hash_partial = coalesce(?4, hash_partial),
                                  file_hash = coalesce(?5, file_hash)
                 WHERE id = ?1 AND file_size IS ?2 AND file_mtime IS ?3",
            )?;
            for (id, size, mtime, partial, full) in hashes {
                stmt.execute(params![
                    id,
                    size,
                    mtime,
                    partial.as_ref().map(<[u8; 16]>::as_slice),
                    full.as_ref().map(<[u8; 16]>::as_slice)
                ])?;
            }
            Ok(())
        })
    }

    /// Ids among `ids` whose path starts with one of `folders` (lowercase, `/` separators,
    /// trailing `/`; compared case-insensitively).
    pub fn tracks_under(&self, ids: &[i64], folders: &[String]) -> Result<Vec<i64>> {
        if ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
        let json = serde_json::to_string(ids)?;
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT id, path_lc FROM track WHERE id IN (SELECT value FROM json_each(?1)) ORDER BY id",
            )?;
            let rows = stmt.query_map([&json], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
            let mut out = Vec::new();
            for row in rows {
                let (id, path) = row?;
                let path = path.replace('\\', "/");
                if folders.iter().any(|f| path.starts_with(f.as_str())) {
                    out.push(id);
                }
            }
            Ok(out)
        })
    }

    /// Facts about the given tracks (missing ids are skipped), in id order.
    pub fn dupe_facts(&self, ids: &[i64]) -> Result<Vec<FactsRow>> {
        if ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
        let json = serde_json::to_string(ids)?;
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT t.id, t.path, t.format, t.bitrate, t.sample_rate, t.duration_ms,
                        (SELECT count(*) FROM cue c WHERE c.track_id = t.id),
                        EXISTS (SELECT 1 FROM beatgrid_marker b WHERE b.track_id = t.id),
                        (SELECT count(DISTINCT pt.playlist_id) FROM playlist_track pt
                           JOIN playlist p ON p.id = pt.playlist_id
                          WHERE pt.track_id = t.id AND p.deleted_at IS NULL),
                        t.play_count, t.date_added, t.missing, t.title, t.artist, t.album, t.genre,
                        t.year, t.comment, t.bpm, t.key_camelot, t.file_size
                 FROM track t WHERE t.id IN (SELECT value FROM json_each(?1)) ORDER BY t.id",
            )?;
            let rows = stmt.query_map([&json], |r| {
                let u = |i: usize| -> rusqlite::Result<Option<u32>> {
                    Ok(r.get::<_, Option<i64>>(i)?
                        .and_then(|v| u32::try_from(v).ok()))
                };
                Ok(FactsRow {
                    id: f(r.get(0)?),
                    path: r.get(1)?,
                    format: r.get(2)?,
                    bitrate: u(3)?,
                    sample_rate: u(4)?,
                    duration_ms: r.get::<_, Option<i64>>(5)?.map(f),
                    cue_count: n(r.get(6)?),
                    has_beatgrid: r.get::<_, i64>(7)? != 0,
                    playlist_count: n(r.get(8)?),
                    play_count: n(r.get(9)?),
                    date_added: f(r.get(10)?),
                    missing: r.get::<_, i64>(11)? != 0,
                    title: r.get(12)?,
                    artist: r.get(13)?,
                    album: r.get(14)?,
                    genre: r.get(15)?,
                    year: u(16)?,
                    comment: r.get(17)?,
                    bpm: r.get(18)?,
                    key_camelot: r.get(19)?,
                    file_size: r.get::<_, Option<i64>>(20)?.map(f),
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Track pairs (`a < b`) the user marked as "not duplicates" (DD-05).
    pub fn dupe_ignored_pairs(&self) -> Result<Vec<(i64, i64)>> {
        self.read(|conn| {
            let mut stmt =
                conn.prepare_cached("SELECT a, b FROM dupe_ignore_pair ORDER BY a, b")?;
            let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Marks pairs as not duplicates (order within a pair doesn't matter). Returns new pairs.
    pub fn add_dupe_ignores(&self, pairs: &[(i64, i64)]) -> Result<usize> {
        if pairs.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("too many pairs"));
        }
        self.write(|tx| {
            let mut stmt =
                tx.prepare_cached("INSERT OR IGNORE INTO dupe_ignore_pair (a, b) VALUES (?1, ?2)")?;
            let mut added = 0;
            for &(x, y) in pairs {
                if x == y {
                    continue;
                }
                added +=
                    stmt.execute(params![x.min(y), x.max(y)])
                        .map_err(|e| match constraint(e) {
                            DbError::Conflict(_) => DbError::Invalid("track not found"),
                            other => other,
                        })?;
            }
            Ok(added)
        })
    }

    /// Forgets every ignored pair and returns them (so they can be restored with
    /// [`Db::add_dupe_ignores`]).
    pub fn clear_dupe_ignores(&self) -> Result<Vec<(i64, i64)>> {
        self.write(|tx| {
            let pairs: Vec<(i64, i64)> = {
                let mut stmt =
                    tx.prepare_cached("SELECT a, b FROM dupe_ignore_pair ORDER BY a, b")?;
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<std::result::Result<_, _>>()?
            };
            tx.execute("DELETE FROM dupe_ignore_pair", [])?;
            Ok(pairs)
        })
    }

    /// Archives (`archived`) or restores tracks as one undoable action. Returns how many
    /// actually changed.
    pub fn archive_tracks(&self, ids: &[i64], archived: bool, now_ms: i64) -> Result<usize> {
        if ids.is_empty() || ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
        self.write(|tx| {
            let batch = Batch::begin(tx, ARCHIVE_LABEL, now_ms)?;
            let value = if archived {
                Json::from(now_ms)
            } else {
                Json::Null
            };
            let mut changed = 0;
            for &id in ids {
                let before = log_len(tx, batch)?;
                batch.set_track_field(tx, id, TrackField::DateArchived, &value, now_ms)?;
                changed += usize::from(log_len(tx, batch)? > before);
            }
            if changed == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(changed)
        })
    }

    /// Merges each group's duplicates into its keeper as **one** undoable action (DD-04, DD-08):
    /// playlist entries, custom tags, cues (option), empty fields (option), best rating, summed
    /// play count, play history and app links move to the keeper, and the duplicates go to the
    /// Archive. Files are not touched (trashing them waits for FILE-04).
    pub fn merge_duplicates(
        &self,
        groups: &[(i64, Vec<i64>)],
        opts: &MergeOptions,
        now_ms: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<MergeReport> {
        let all = validate(groups)?;
        let all_json = serde_json::to_string(&all)?;
        self.write(|tx| {
            let live: i64 = tx.query_row(
                "SELECT count(*) FROM track WHERE id IN (SELECT value FROM json_each(?1))",
                [&all_json],
                |r| r.get(0),
            )?;
            if usize::try_from(live).ok() != Some(all.len()) {
                return Err(DbError::Invalid("track not found"));
            }
            let archived: i64 = tx.query_row(
                "SELECT count(*) FROM track
                 WHERE id IN (SELECT value FROM json_each(?1)) AND date_archived IS NOT NULL",
                [&all_json],
                |r| r.get(0),
            )?;
            if archived > 0 {
                return Err(DbError::Invalid("an archived track can't be merged"));
            }
            let batch = Batch::begin(tx, MERGE_LABEL, now_ms)?;
            let mut report = MergeReport::default();
            for (keeper, dupes) in groups {
                if cancelled() {
                    return Err(DbError::Cancelled);
                }
                report.locked_skipped += merge_group(tx, batch, *keeper, dupes, *opts, now_ms)?;
                report.groups += 1;
                report.archived += u32::try_from(dupes.len()).unwrap_or(u32::MAX);
            }
            report.playlist_entries = merge_playlists(tx, batch, groups)?;
            Ok(report)
        })
    }
}

fn log_len(tx: &Transaction<'_>, batch: Batch) -> Result<i64> {
    Ok(tx.query_row(
        "SELECT count(*) FROM edit_log WHERE batch_id = ?1",
        [batch.id()],
        |r| r.get(0),
    )?)
}

/// Checks the groups' shape; returns every id involved.
fn validate(groups: &[(i64, Vec<i64>)]) -> Result<Vec<i64>> {
    let mut seen = HashSet::new();
    let mut all = Vec::new();
    for (keeper, dupes) in groups {
        if dupes.is_empty() {
            return Err(DbError::Invalid("a group needs at least one duplicate"));
        }
        for id in std::iter::once(keeper).chain(dupes) {
            if !seen.insert(*id) {
                return Err(DbError::Invalid("a track is in two places in this merge"));
            }
            all.push(*id);
        }
        if all.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("track count out of range"));
        }
    }
    if all.is_empty() {
        return Err(DbError::Invalid("nothing to merge"));
    }
    Ok(all)
}

/// Fields a merge may fill from a duplicate when the keeper's is empty.
const FILL_FIELDS: &[TrackField] = &[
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
    TrackField::Bpm,
];
const KEY_FIELDS: &[TrackField] = &[
    TrackField::KeyCamelot,
    TrackField::KeyOpen,
    TrackField::KeyMusical,
];

fn is_empty(v: &Json) -> bool {
    match v {
        Json::Null => true,
        Json::String(s) => s.trim().is_empty(),
        _ => false,
    }
}

/// Values of `fields` of one track, as JSON.
fn read_fields(tx: &Transaction<'_>, id: i64, fields: &[TrackField]) -> Result<Vec<Json>> {
    let cols = fields
        .iter()
        .map(|f| f.column())
        .collect::<Vec<_>>()
        .join(", ");
    Ok(tx.query_row(
        // Columns come from the closed TrackField enum.
        &format!("SELECT {cols} FROM track WHERE id = ?1"),
        [id],
        |r| {
            (0..fields.len())
                .map(|i| Ok(sql_to_json(r.get::<_, SqlValue>(i)?)))
                .collect::<rusqlite::Result<Vec<_>>>()
        },
    )?)
}

fn merge_group(
    tx: &Transaction<'_>,
    batch: Batch,
    keeper: i64,
    dupes: &[i64],
    opts: MergeOptions,
    now_ms: i64,
) -> Result<u32> {
    let mut skipped = 0u32;
    // Cues.
    if opts.copy_cues && read_cues(tx, keeper)?.as_array().is_some_and(Vec::is_empty) {
        for &d in dupes {
            let cues = read_cues(tx, d)?;
            if cues.as_array().is_some_and(|a| !a.is_empty()) {
                write_cues(tx, keeper, &cues)?;
                batch.log_raw(tx, TRACK_CUES, keeper, "cues", &json!([]), &cues)?;
                break;
            }
        }
    }

    // Custom tags: union.
    for &d in dupes {
        let tags: Vec<i64> = {
            let mut stmt = tx.prepare_cached(
                "SELECT tag_id FROM track_tag WHERE track_id = ?1 ORDER BY tag_id",
            )?;
            stmt.query_map([d], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?
        };
        for tag in tags {
            batch.set_track_tag(tx, keeper, tag, true)?;
        }
    }

    // Empty fields.
    if opts.fill_empty_fields {
        for &field in FILL_FIELDS {
            let current = read_fields(tx, keeper, &[field])?;
            if !current.first().is_none_or(is_empty) {
                continue;
            }
            for &d in dupes {
                let v = read_fields(tx, d, &[field])?;
                if let Some(v) = v.into_iter().next().filter(|v| !is_empty(v)) {
                    skipped += locked(batch.set_track_field(tx, keeper, field, &v, now_ms)?);
                    break;
                }
            }
        }
        // The three key notations belong together: take them from one duplicate.
        if read_fields(tx, keeper, KEY_FIELDS)?.iter().all(is_empty) {
            for &d in dupes {
                let keys = read_fields(tx, d, KEY_FIELDS)?;
                if keys.iter().any(|k| !is_empty(k)) {
                    for (field, v) in KEY_FIELDS.iter().zip(&keys) {
                        skipped += locked(batch.set_track_field(tx, keeper, *field, v, now_ms)?);
                    }
                    break;
                }
            }
        }
    }

    skipped += merge_stats(tx, batch, keeper, dupes, now_ms)?;

    for &d in dupes {
        repoint_history(tx, batch, d, keeper)?;
        repoint_links(tx, batch, d, keeper)?;
        skipped += locked(batch.set_track_field(
            tx,
            d,
            TrackField::DateArchived,
            &Json::from(now_ms),
            now_ms,
        )?);
    }
    Ok(skipped)
}

/// Rating = best, play count = sum, color = keeper's else the first duplicate's. Returns the
/// writes skipped because the keeper's field is locked.
fn merge_stats(
    tx: &Transaction<'_>,
    batch: Batch,
    keeper: i64,
    dupes: &[i64],
    now_ms: i64,
) -> Result<u32> {
    let mut skipped = 0u32;
    let mut ids = vec![keeper];
    ids.extend_from_slice(dupes);
    let stats: Vec<(Option<i64>, i64, Option<i64>)> = ids
        .iter()
        .map(|&id| {
            tx.query_row(
                "SELECT rating, play_count, color FROM track WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(Into::into)
        })
        .collect::<Result<_>>()?;
    if let Some(best) = stats.iter().filter_map(|s| s.0).max() {
        skipped += locked(batch.set_track_field(
            tx,
            keeper,
            TrackField::Rating,
            &Json::from(best),
            now_ms,
        )?);
    }
    let plays: i64 = stats.iter().map(|s| s.1).sum();
    skipped += locked(batch.set_track_field(
        tx,
        keeper,
        TrackField::PlayCount,
        &Json::from(plays),
        now_ms,
    )?);
    if stats.first().is_some_and(|s| s.2.is_none())
        && let Some(color) = stats.iter().find_map(|s| s.2)
    {
        skipped += locked(batch.set_track_field(
            tx,
            keeper,
            TrackField::Color,
            &Json::from(color),
            now_ms,
        )?);
    }
    Ok(skipped)
}

/// 1 when a write was skipped because the field is locked.
fn locked(w: crate::history::Written) -> u32 {
    u32::from(w == crate::history::Written::Locked)
}

/// Playlist entries of every duplicate → its keeper, one snapshot per playlist.
fn merge_playlists(tx: &Transaction<'_>, batch: Batch, groups: &[(i64, Vec<i64>)]) -> Result<u32> {
    let to_keeper: HashMap<i64, i64> = groups
        .iter()
        .flat_map(|(k, ds)| ds.iter().map(move |d| (*d, *k)))
        .collect();
    let dupes = serde_json::to_string(&to_keeper.keys().collect::<Vec<_>>())?;
    let lists: Vec<i64> = {
        let mut stmt = tx.prepare_cached(
            "SELECT DISTINCT playlist_id FROM playlist_track
             WHERE track_id IN (SELECT value FROM json_each(?1)) ORDER BY playlist_id",
        )?;
        stmt.query_map([&dupes], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    let mut moved = 0u32;
    for list in lists {
        let old = read_aspect(tx, list, Aspect::Tracks)?;
        let entries: Vec<i64> = old
            .as_array()
            .map(|a| a.iter().filter_map(Json::as_i64).collect())
            .unwrap_or_default();
        let present: HashSet<i64> = entries.iter().copied().collect();
        let mut emitted: HashSet<i64> = HashSet::new();
        let mut new: Vec<Json> = Vec::with_capacity(entries.len());
        for id in entries {
            match to_keeper.get(&id) {
                None => new.push(Json::from(id)),
                Some(&k) => {
                    moved += 1;
                    // The keeper may already be in the list (then the entry is dropped); a
                    // second duplicate of the same keeper doesn't add it twice.
                    if !present.contains(&k) && emitted.insert(k) {
                        new.push(Json::from(k));
                    }
                }
            }
        }
        batch.set_list(tx, list, Aspect::Tracks, &Json::Array(new))?;
    }
    Ok(moved)
}

fn repoint_history(tx: &Transaction<'_>, batch: Batch, from: i64, to: i64) -> Result<()> {
    let rows: Vec<(i64, i64)> = {
        let mut stmt = tx.prepare_cached(
            "SELECT session_id, position FROM history_entry WHERE track_id = ?1
             ORDER BY session_id, position",
        )?;
        stmt.query_map([from], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?
    };
    for (session, position) in rows {
        write_history(tx, session, position, to)?;
        batch.log_raw(
            tx,
            HISTORY_ENTRY,
            session,
            &position.to_string(),
            &Json::from(from),
            &Json::from(to),
        )?;
    }
    Ok(())
}

fn write_history(tx: &Transaction<'_>, session: i64, position: i64, track: i64) -> Result<()> {
    let changed = tx
        .prepare_cached(
            "UPDATE history_entry SET track_id = ?3 WHERE session_id = ?1 AND position = ?2",
        )?
        .execute(params![session, position, track])
        .map_err(constraint)?;
    if changed == 1 {
        Ok(())
    } else {
        Err(DbError::Conflict("a play history entry no longer exists"))
    }
}

fn hex(b: &[u8]) -> String {
    use std::fmt::Write;
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

/// A track's link to `app` as JSON (`null` = none).
fn read_link(tx: &Transaction<'_>, track: i64, app: &str) -> Result<Json> {
    let row: Option<(Option<String>, Option<Vec<u8>>)> = tx
        .prepare_cached(
            "SELECT external_id, last_synced_hash FROM app_link WHERE track_id = ?1 AND app = ?2",
        )?
        .query_row(params![track, app], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(row.map_or(
        Json::Null,
        |(id, h)| json!({ "externalId": id, "hash": h.map(|h| hex(&h)) }),
    ))
}

fn write_link(tx: &Transaction<'_>, track: i64, app: &str, value: &Json) -> Result<()> {
    let bad = || DbError::Invalid("bad app link in history");
    if value.is_null() {
        tx.execute(
            "DELETE FROM app_link WHERE track_id = ?1 AND app = ?2",
            params![track, app],
        )?;
        return Ok(());
    }
    let ext = value.get("externalId").and_then(Json::as_str);
    let hash = match value.get("hash").and_then(Json::as_str) {
        Some(h) => Some(unhex(h).ok_or_else(bad)?),
        None => None,
    };
    tx.execute(
        "INSERT INTO app_link (track_id, app, external_id, last_synced_hash) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(track_id, app) DO UPDATE SET external_id = excluded.external_id,
                                                  last_synced_hash = excluded.last_synced_hash",
        params![track, app, ext, hash],
    )
    .map_err(constraint)?;
    Ok(())
}

/// Moves app links to the keeper where it has none for that app.
fn repoint_links(tx: &Transaction<'_>, batch: Batch, from: i64, to: i64) -> Result<()> {
    let apps: Vec<String> = {
        let mut stmt =
            tx.prepare_cached("SELECT app FROM app_link WHERE track_id = ?1 ORDER BY app")?;
        stmt.query_map([from], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    for app in apps {
        if !read_link(tx, to, &app)?.is_null() {
            continue;
        }
        let link = read_link(tx, from, &app)?;
        write_link(tx, to, &app, &link)?;
        batch.log_raw(tx, APP_LINK, to, &app, &Json::Null, &link)?;
        write_link(tx, from, &app, &Json::Null)?;
        batch.log_raw(tx, APP_LINK, from, &app, &link, &Json::Null)?;
    }
    Ok(())
}

/// A track's cues as JSON, in id order.
fn read_cues(tx: &Transaction<'_>, track: i64) -> Result<Json> {
    let mut stmt = tx.prepare_cached(
        "SELECT kind, slot, start_ms, end_ms, label, color, locked FROM cue
         WHERE track_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([track], |r| {
        Ok(json!({
            "kind": r.get::<_, String>(0)?,
            "slot": r.get::<_, Option<i64>>(1)?,
            "startMs": r.get::<_, f64>(2)?,
            "endMs": r.get::<_, Option<f64>>(3)?,
            "label": r.get::<_, Option<String>>(4)?,
            "color": r.get::<_, Option<i64>>(5)?,
            "locked": r.get::<_, i64>(6)?,
        }))
    })?;
    Ok(Json::Array(
        rows.collect::<std::result::Result<Vec<_>, _>>()?,
    ))
}

fn write_cues(tx: &Transaction<'_>, track: i64, cues: &Json) -> Result<()> {
    let bad = || DbError::Invalid("bad cue in history");
    let list = cues.as_array().ok_or_else(bad)?;
    tx.execute("DELETE FROM cue WHERE track_id = ?1", [track])?;
    let mut insert = tx.prepare_cached(
        "INSERT INTO cue (track_id, kind, slot, start_ms, end_ms, label, color, locked)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for c in list {
        insert
            .execute(params![
                track,
                c.get("kind").and_then(Json::as_str).ok_or_else(bad)?,
                c.get("slot").and_then(Json::as_i64),
                c.get("startMs").and_then(Json::as_f64).ok_or_else(bad)?,
                c.get("endMs").and_then(Json::as_f64),
                c.get("label").and_then(Json::as_str),
                c.get("color").and_then(Json::as_i64),
                c.get("locked").and_then(Json::as_i64).unwrap_or(0),
            ])
            .map_err(constraint)?;
    }
    Ok(())
}

/// Replays one merge-owned history entry. `(expected, value)` are the JSON texts the current
/// state must equal and the state to restore. Returns `false` for an entity that isn't ours.
pub(crate) fn replay_merge_entity(
    tx: &Transaction<'_>,
    entity: &str,
    entity_id: i64,
    field: &str,
    (expected, value): (&str, &str),
) -> Result<bool> {
    if ![TRACK_CUES, HISTORY_ENTRY, APP_LINK].contains(&entity) {
        return Ok(false);
    }
    let expected: Json = serde_json::from_str(expected)?;
    let value: Json = serde_json::from_str(value)?;
    let changed = || DbError::Conflict("a value was changed after this action");
    match entity {
        TRACK_CUES => {
            if read_cues(tx, entity_id)? != expected {
                return Err(changed());
            }
            write_cues(tx, entity_id, &value)?;
        }
        HISTORY_ENTRY => {
            let bad = || DbError::Invalid("bad history entry in log");
            let position: i64 = field.parse().map_err(|_| bad())?;
            let current: Option<i64> = tx
                .prepare_cached(
                    "SELECT track_id FROM history_entry WHERE session_id = ?1 AND position = ?2",
                )?
                .query_row(params![entity_id, position], |r| r.get(0))
                .optional()?;
            if current.map(Json::from).as_ref() != Some(&expected) {
                return Err(changed());
            }
            write_history(tx, entity_id, position, value.as_i64().ok_or_else(bad)?)?;
        }
        _ => {
            if read_link(tx, entity_id, field)? != expected {
                return Err(changed());
            }
            write_link(tx, entity_id, field, &value)?;
        }
    }
    Ok(true)
}

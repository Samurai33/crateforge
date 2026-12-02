//! Writes for the library importer (LIB-01): upsert scanned files, skip unchanged ones, flag
//! files that disappeared.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, types::Value};

use crate::{
    Db, Result,
    history::{FieldSource, TrackField, is_locked, record_source},
};

/// Tag columns a rescan refreshes from the file and that field locks protect (SAFE-08).
const SCANNED: &[&str] = &[
    "title",
    "artist",
    "remixer",
    "album",
    "album_artist",
    "label",
    "genre",
    "composer",
    "grouping",
    "comment",
    "mix",
    "producer",
    "lyricist",
    "publisher",
    "year",
    "track_no",
    "disc_no",
    "bpm",
    "key_camelot",
    "key_open",
    "key_musical",
    "rating",
];

/// `col = coalesce(excluded.col, col)`, unless the field is locked on the existing row.
fn guarded(col: &str) -> String {
    let lock = if col.starts_with("key_") {
        "key_camelot"
    } else {
        col
    };
    format!(
        "{col} = CASE WHEN EXISTS (SELECT 1 FROM field_meta m WHERE m.track_id = track.id \
         AND m.field = '{lock}' AND m.locked = 1) THEN {col} ELSE coalesce(excluded.{col}, {col}) END"
    )
}

/// One scanned file with its tags, ready to store.
#[derive(Debug, Clone, Default)]
pub struct NewTrack {
    pub path: String,
    pub file_size: i64,
    pub file_mtime: i64,
    pub format: &'static str,
    pub duration_ms: Option<i64>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    /// MP3 encoder string (SYNC-17); `None` = unknown or not an MP3.
    pub encoder: Option<String>,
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
    /// LIB-17: subtitle frame.
    pub mix: Option<String>,
    pub producer: Option<String>,
    pub lyricist: Option<String>,
    pub publisher: Option<String>,
    pub year: Option<i64>,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    pub isrc: Option<String>,
    pub bpm: Option<f64>,
    pub key_camelot: Option<&'static str>,
    pub key_open: Option<&'static str>,
    pub key_musical: Option<&'static str>,
    pub rating: Option<i64>,
    /// SHA-256 of the embedded cover; `Some("")` = checked, no cover (`None` is never stored).
    pub art_sha: Option<String>,
}

impl Db {
    /// `path → (size, mtime, art_checked)` for every track under `prefix` (a root path key ending
    /// in `/`). `art_checked` is false for rows imported before covers were read.
    pub fn known_files(&self, prefix: &str) -> Result<HashMap<String, (i64, i64, bool)>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT path, coalesce(file_size, -1), coalesce(file_mtime, -1), art_sha IS NOT NULL
                 FROM track WHERE substr(path, 1, length(?1)) = ?1",
            )?;
            let rows = stmt.query_map([prefix], |r| {
                Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
            })?;
            rows.collect::<std::result::Result<HashMap<_, _>, _>>()
                .map_err(Into::into)
        })
    }

    /// Inserts new tracks and refreshes changed ones in a single transaction. Keeps `date_added`
    /// and anything the user set that the file doesn't carry, and never overwrites a locked field
    /// (SAFE-08); fields it changes on a known track are recorded with source `file`. Returns
    /// rows written.
    pub fn upsert_tracks(&self, tracks: &[NewTrack], now_ms: i64) -> Result<usize> {
        let updates = SCANNED
            .iter()
            .map(|c| guarded(c))
            .collect::<Vec<_>>()
            .join(",\n                   ");
        let sql = format!(
            "INSERT INTO track (path, path_lc, file_size, file_mtime, format, duration_ms,
                   bitrate, sample_rate, bit_depth, channels, title, artist, remixer, album,
                   album_artist, label, genre, composer, grouping, comment, year, track_no, disc_no,
                   isrc, bpm, key_camelot, key_open, key_musical, rating, date_added, date_modified,
                   missing, art_sha, encoder, mix, producer, lyricist, publisher)
                 VALUES (?1, lower(?1), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                   ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?29, 0,
                   ?30, ?31, ?32, ?33, ?34, ?35)
                 ON CONFLICT(path) DO UPDATE SET
                   hash_partial = CASE WHEN file_size IS excluded.file_size
                       AND file_mtime IS excluded.file_mtime THEN hash_partial END,
                   file_hash = CASE WHEN file_size IS excluded.file_size
                       AND file_mtime IS excluded.file_mtime THEN file_hash END,
                   file_size = excluded.file_size, file_mtime = excluded.file_mtime,
                   format = excluded.format, duration_ms = excluded.duration_ms,
                   bitrate = excluded.bitrate, sample_rate = excluded.sample_rate,
                   bit_depth = excluded.bit_depth, channels = excluded.channels,
                   isrc = coalesce(excluded.isrc, isrc),
                   {updates},
                   date_modified = excluded.date_modified, missing = 0,
                   art_sha = coalesce(excluded.art_sha, art_sha),
                   encoder = excluded.encoder"
        );
        let old_sql = format!(
            "SELECT id, {} FROM track WHERE path = ?1",
            SCANNED.join(", ")
        );
        self.write(|tx| {
            let mut stmt = tx.prepare_cached(&sql)?;
            let mut old_stmt = tx.prepare_cached(&old_sql)?;
            let mut written = 0;
            for t in tracks {
                let old: Option<Vec<Value>> = old_stmt
                    .query_row([&t.path], |r| {
                        (0..=SCANNED.len()).map(|i| r.get::<_, Value>(i)).collect()
                    })
                    .map(Some)
                    .or_else(|e| match e {
                        rusqlite::Error::QueryReturnedNoRows => Ok(None),
                        other => Err(other),
                    })?;
                written += stmt.execute(params![
                    t.path,
                    t.file_size,
                    t.file_mtime,
                    t.format,
                    t.duration_ms,
                    t.bitrate,
                    t.sample_rate,
                    t.bit_depth,
                    t.channels,
                    t.title,
                    t.artist,
                    t.remixer,
                    t.album,
                    t.album_artist,
                    t.label,
                    t.genre,
                    t.composer,
                    t.grouping,
                    t.comment,
                    t.year,
                    t.track_no,
                    t.disc_no,
                    t.isrc,
                    t.bpm,
                    t.key_camelot,
                    t.key_open,
                    t.key_musical,
                    t.rating,
                    now_ms,
                    t.art_sha,
                    t.encoder,
                    t.mix,
                    t.producer,
                    t.lyricist,
                    t.publisher,
                ])?;
                if let Some(old) = old {
                    record_scan_changes(tx, t, &old, now_ms)?;
                }
            }
            Ok(written)
        })
    }

    /// After a complete scan of `prefix`: flags tracks under it that weren't found as missing
    /// (LIB-08) and clears the flag on those that reappeared. Never deletes anything. Returns how
    /// many tracks became missing.
    pub fn mark_missing(&self, prefix: &str, present: &HashSet<String>) -> Result<usize> {
        let known = self.known_files(prefix)?;
        self.write(|tx| {
            let mut set = tx.prepare_cached(
                "UPDATE track SET missing = ?2 WHERE path = ?1 AND missing != ?2",
            )?;
            let mut flagged = 0;
            for path in known.keys() {
                let is_missing = !present.contains(path);
                let changed = set.execute(params![path, i64::from(is_missing)])?;
                if is_missing {
                    flagged += changed;
                }
            }
            Ok(flagged)
        })
    }
}

/// The scanned value of a [`SCANNED`] column, as stored.
fn scanned_value(t: &NewTrack, col: &str) -> Value {
    let text = |v: &Option<String>| v.clone().map_or(Value::Null, Value::Text);
    let int = |v: Option<i64>| v.map_or(Value::Null, Value::Integer);
    let stat = |v: Option<&'static str>| v.map_or(Value::Null, |s| Value::Text(s.to_owned()));
    match col {
        "title" => text(&t.title),
        "artist" => text(&t.artist),
        "remixer" => text(&t.remixer),
        "album" => text(&t.album),
        "album_artist" => text(&t.album_artist),
        "label" => text(&t.label),
        "genre" => text(&t.genre),
        "composer" => text(&t.composer),
        "grouping" => text(&t.grouping),
        "comment" => text(&t.comment),
        "mix" => text(&t.mix),
        "producer" => text(&t.producer),
        "lyricist" => text(&t.lyricist),
        "publisher" => text(&t.publisher),
        "year" => int(t.year),
        "track_no" => int(t.track_no),
        "disc_no" => int(t.disc_no),
        "bpm" => t.bpm.map_or(Value::Null, Value::Real),
        "key_camelot" => stat(t.key_camelot),
        "key_open" => stat(t.key_open),
        "key_musical" => stat(t.key_musical),
        "rating" => int(t.rating),
        _ => Value::Null,
    }
}

/// After a rescan of a known track: records source `file` for every unlocked field whose value
/// the file changed (`old` = id followed by the [`SCANNED`] columns before the upsert).
fn record_scan_changes(
    tx: &rusqlite::Transaction<'_>,
    t: &NewTrack,
    old: &[Value],
    now_ms: i64,
) -> Result<()> {
    let Some(Value::Integer(id)) = old.first() else {
        return Ok(());
    };
    for (col, before) in SCANNED.iter().zip(old.iter().skip(1)) {
        let new = scanned_value(t, col);
        if matches!(new, Value::Null) || &new == before {
            continue;
        }
        if let Some(field) = TrackField::from_column(col)
            && !is_locked(tx, *id, field)?
        {
            record_source(tx, *id, field, FieldSource::File, now_ms)?;
        }
    }
    Ok(())
}

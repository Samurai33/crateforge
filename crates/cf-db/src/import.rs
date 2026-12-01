//! Writes for the library importer (LIB-01): upsert scanned files, skip unchanged ones, flag
//! files that disappeared.

use std::collections::{HashMap, HashSet};

use rusqlite::params;

use crate::{Db, Result};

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
    /// and anything the user set that the file doesn't carry. Returns rows written.
    pub fn upsert_tracks(&self, tracks: &[NewTrack], now_ms: i64) -> Result<usize> {
        self.write(|tx| {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO track (path, path_lc, file_size, file_mtime, format, duration_ms,
                   bitrate, sample_rate, bit_depth, channels, title, artist, remixer, album,
                   album_artist, label, genre, composer, grouping, comment, year, track_no, disc_no,
                   isrc, bpm, key_camelot, key_open, key_musical, rating, date_added, date_modified,
                   missing, art_sha, encoder)
                 VALUES (?1, lower(?1), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                   ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26, ?27, ?28, ?29, ?29, 0, ?30, ?31)
                 ON CONFLICT(path) DO UPDATE SET
                   hash_partial = CASE WHEN file_size IS excluded.file_size
                       AND file_mtime IS excluded.file_mtime THEN hash_partial END,
                   file_hash = CASE WHEN file_size IS excluded.file_size
                       AND file_mtime IS excluded.file_mtime THEN file_hash END,
                   file_size = excluded.file_size, file_mtime = excluded.file_mtime,
                   format = excluded.format, duration_ms = excluded.duration_ms,
                   bitrate = excluded.bitrate, sample_rate = excluded.sample_rate,
                   bit_depth = excluded.bit_depth, channels = excluded.channels,
                   title = coalesce(excluded.title, title), artist = coalesce(excluded.artist, artist),
                   remixer = coalesce(excluded.remixer, remixer), album = coalesce(excluded.album, album),
                   album_artist = coalesce(excluded.album_artist, album_artist),
                   label = coalesce(excluded.label, label), genre = coalesce(excluded.genre, genre),
                   composer = coalesce(excluded.composer, composer),
                   grouping = coalesce(excluded.grouping, grouping),
                   comment = coalesce(excluded.comment, comment), year = coalesce(excluded.year, year),
                   track_no = coalesce(excluded.track_no, track_no),
                   disc_no = coalesce(excluded.disc_no, disc_no), isrc = coalesce(excluded.isrc, isrc),
                   bpm = coalesce(excluded.bpm, bpm),
                   key_camelot = coalesce(excluded.key_camelot, key_camelot),
                   key_open = coalesce(excluded.key_open, key_open),
                   key_musical = coalesce(excluded.key_musical, key_musical),
                   rating = coalesce(excluded.rating, rating),
                   date_modified = excluded.date_modified, missing = 0,
                   art_sha = coalesce(excluded.art_sha, art_sha),
                   encoder = excluded.encoder",
            )?;
            let mut written = 0;
            for t in tracks {
                written += stmt.execute(params![
                    t.path, t.file_size, t.file_mtime, t.format, t.duration_ms, t.bitrate,
                    t.sample_rate, t.bit_depth, t.channels, t.title, t.artist, t.remixer, t.album,
                    t.album_artist, t.label, t.genre, t.composer, t.grouping, t.comment, t.year,
                    t.track_no, t.disc_no, t.isrc, t.bpm, t.key_camelot, t.key_open, t.key_musical,
                    t.rating, now_ms, t.art_sha, t.encoder,
                ])?;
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

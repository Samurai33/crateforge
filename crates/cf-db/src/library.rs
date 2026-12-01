//! Paged track queries for the grid (ARCHITECTURE.md §3: the UI never receives the whole library).
//!
//! Sorting uses a closed [`TrackColumn`] enum and search goes through FTS5 with sanitized prefix
//! terms bound as a parameter, so no user input is ever interpolated into SQL.

use rusqlite::{Connection, params_from_iter, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Db, Result};

/// Largest window the UI may request at once.
pub const MAX_PAGE: u32 = 500;

/// Columns the grid can sort by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TrackColumn {
    Title,
    Artist,
    Album,
    Genre,
    Label,
    Bpm,
    Key,
    Duration,
    Bitrate,
    Year,
    Rating,
    Format,
    DateAdded,
}

impl TrackColumn {
    /// SQL expression; `&'static str` from a closed set, safe to interpolate.
    fn sql(self) -> &'static str {
        match self {
            Self::Title => "title COLLATE NOCASE",
            Self::Artist => "artist COLLATE NOCASE",
            Self::Album => "album COLLATE NOCASE",
            Self::Genre => "genre COLLATE NOCASE",
            Self::Label => "label COLLATE NOCASE",
            Self::Bpm => "bpm",
            Self::Key => "key_camelot",
            Self::Duration => "duration_ms",
            Self::Bitrate => "bitrate",
            Self::Year => "year",
            Self::Rating => "rating",
            Self::Format => "format",
            Self::DateAdded => "date_added",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SortSpec {
    pub column: TrackColumn,
    pub descending: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackQuery {
    pub offset: u32,
    pub limit: u32,
    pub sort: Option<SortSpec>,
    /// Free text; matched as prefix terms against title, artist, remixer, album, label, genre, comment.
    pub search: Option<String>,
}

/// One row of the track grid. Numbers are `f64`/`u32` so they map to plain JS numbers.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackRow {
    pub id: f64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub genre: Option<String>,
    pub label: Option<String>,
    pub bpm: Option<f64>,
    pub key: Option<String>,
    pub duration_ms: Option<f64>,
    pub bitrate: Option<u32>,
    pub year: Option<u32>,
    pub rating: Option<u32>,
    pub format: Option<String>,
    pub date_added: f64,
    pub missing: bool,
    /// SHA-256 of the cover thumbnail in the art cache (`cfart://`), if the file has one.
    pub art: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackPage {
    /// Rows matching the query (for `aria-rowcount` and the scrollbar).
    pub total: u32,
    pub offset: u32,
    pub rows: Vec<TrackRow>,
    /// Tracks in the whole library whose file is missing (LIB-08 banner).
    pub missing: u32,
}

/// What opening a track's file needs (player, waveform, art).
#[derive(Debug, Clone)]
pub struct TrackFile {
    /// Stored library path (NFC, forward slashes).
    pub path: String,
    pub format: Option<String>,
    pub duration_ms: Option<i64>,
    pub file_size: Option<i64>,
    pub file_mtime: Option<i64>,
}

impl Db {
    /// `None` when the track doesn't exist.
    pub fn track_file(&self, id: i64) -> Result<Option<TrackFile>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT path, format, duration_ms, file_size, file_mtime FROM track WHERE id = ?1",
            )?;
            let mut rows = stmt.query_map([id], |r| {
                Ok(TrackFile {
                    path: r.get(0)?,
                    format: r.get(1)?,
                    duration_ms: r.get(2)?,
                    file_size: r.get(3)?,
                    file_mtime: r.get(4)?,
                })
            })?;
            Ok(rows.next().transpose()?)
        })
    }

    pub fn track_page(&self, q: &TrackQuery) -> Result<TrackPage> {
        let fts = q.search.as_deref().and_then(fts_query);
        self.read(|conn| {
            let total = count(conn, fts.as_deref())?;
            let rows = rows(conn, q, fts.as_deref())?;
            let missing: i64 = conn
                .prepare_cached("SELECT count(*) FROM track WHERE missing = 1")?
                .query_row([], |r| r.get(0))?;
            Ok(TrackPage {
                total,
                offset: q.offset,
                rows,
                missing: u32::try_from(missing).unwrap_or(u32::MAX),
            })
        })
    }
}

/// Turns free text into an FTS5 query of quoted prefix terms (`"dee"* "hou"*`). Quoting each
/// term neutralizes FTS5 operators (`OR`, `NEAR`, `-`, `:` …). `None` = no usable term.
fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split_whitespace()
        .map(|t| {
            t.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|t| !t.is_empty())
        .take(8)
        .map(|t| format!("\"{t}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

fn count(conn: &Connection, fts: Option<&str>) -> Result<u32> {
    let n: i64 = match fts {
        Some(m) => conn
            .prepare_cached("SELECT count(*) FROM track_fts WHERE track_fts MATCH ?1")?
            .query_row([m], |r| r.get(0))?,
        None => conn
            .prepare_cached("SELECT count(*) FROM track")?
            .query_row([], |r| r.get(0))?,
    };
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

fn rows(conn: &Connection, q: &TrackQuery, fts: Option<&str>) -> Result<Vec<TrackRow>> {
    let order = q.sort.map_or_else(
        || "t.id".to_owned(),
        |s| {
            format!(
                "{} {}, t.id",
                s.column.sql(),
                if s.descending { "DESC" } else { "ASC" }
            )
        },
    );
    let filter = if fts.is_some() {
        "WHERE t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?1)"
    } else {
        ""
    };
    let (limit_p, offset_p) = if fts.is_some() {
        ("?2", "?3")
    } else {
        ("?1", "?2")
    };
    let sql = format!(
        "SELECT t.id, t.title, t.artist, t.album, t.genre, t.label, t.bpm, t.key_camelot,
                t.duration_ms, t.bitrate, t.year, t.rating, t.format, t.date_added, t.missing,
                nullif(t.art_sha, '')
         FROM track t {filter} ORDER BY {order} LIMIT {limit_p} OFFSET {offset_p}"
    );
    let mut params: Vec<SqlValue> = Vec::with_capacity(3);
    if let Some(m) = fts {
        params.push(SqlValue::Text(m.to_owned()));
    }
    params.push(SqlValue::Integer(i64::from(q.limit.min(MAX_PAGE))));
    params.push(SqlValue::Integer(i64::from(q.offset)));
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(params_from_iter(params), |r| {
        let opt_u32 = |i: usize| -> rusqlite::Result<Option<u32>> {
            Ok(r.get::<_, Option<i64>>(i)?
                .and_then(|v| u32::try_from(v).ok()))
        };
        #[allow(clippy::cast_precision_loss)] // ids/ms/timestamps stay far below 2^53
        let as_f64 = |v: i64| v as f64;
        Ok(TrackRow {
            id: as_f64(r.get(0)?),
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            genre: r.get(4)?,
            label: r.get(5)?,
            bpm: r.get(6)?,
            key: r.get(7)?,
            duration_ms: r.get::<_, Option<i64>>(8)?.map(as_f64),
            bitrate: opt_u32(9)?,
            year: opt_u32(10)?,
            rating: opt_u32(11)?,
            format: r.get(12)?,
            date_added: as_f64(r.get(13)?),
            missing: r.get::<_, i64>(14)? != 0,
            art: r.get(15)?,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::fts_query;

    #[test]
    fn fts_terms_are_sanitized() {
        assert_eq!(
            fts_query("deep house").as_deref(),
            Some("\"deep\"* \"house\"*")
        );
        assert_eq!(
            fts_query("a OR b NEAR(c) -d \"e").as_deref(),
            Some("\"a\"* \"OR\"* \"b\"* \"NEARc\"* \"d\"* \"e\"*")
        );
        assert_eq!(fts_query("  ** ()  "), None);
        assert_eq!(fts_query("Beyoncé").as_deref(), Some("\"Beyoncé\"*"));
    }
}

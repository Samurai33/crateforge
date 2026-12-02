//! Paged track queries for the grid (ARCHITECTURE.md §3: the UI never receives the whole library).
//!
//! Sorting uses a closed [`TrackColumn`] enum and search goes through [`crate::query`] (closed
//! field set, bound values, sanitized FTS5 terms), so no user input is ever interpolated into SQL.

use std::sync::atomic::Ordering;

use rusqlite::{Connection, OptionalExtension, params_from_iter, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Db, DbError, Result, query::Filter};

/// Largest window the UI may request at once.
pub const MAX_PAGE: u32 = 500;
/// Sort levels honored (primary + two tie-breakers).
pub const MAX_SORTS: usize = 3;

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
    Remixer,
    AlbumArtist,
    Composer,
    Grouping,
    Comment,
    TrackNo,
    Energy,
    SampleRate,
    Size,
    Path,
    DateModified,
    PlayCount,
    LastPlayed,
    Mix,
    Producer,
    Lyricist,
    Publisher,
    Comment2,
    Extra1,
    Extra2,
    Danceability,
    Popularity,
    Happiness,
    DateArchived,
    /// Analyzed or not (LIB-15 rule).
    Analyzed,
    /// Archived, missing, broken or ok (LIB-18 file status column).
    FileStatus,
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
            Self::Remixer => "remixer COLLATE NOCASE",
            Self::AlbumArtist => "album_artist COLLATE NOCASE",
            Self::Composer => "composer COLLATE NOCASE",
            Self::Grouping => "grouping COLLATE NOCASE",
            Self::Comment => "comment COLLATE NOCASE",
            Self::TrackNo => "track_no",
            Self::Energy => "energy",
            Self::SampleRate => "sample_rate",
            Self::Size => "file_size",
            Self::Path => "path COLLATE NOCASE",
            Self::DateModified => "date_modified",
            Self::PlayCount => "play_count",
            Self::LastPlayed => "last_played",
            Self::Mix => "mix COLLATE NOCASE",
            Self::Producer => "producer COLLATE NOCASE",
            Self::Lyricist => "lyricist COLLATE NOCASE",
            Self::Publisher => "publisher COLLATE NOCASE",
            Self::Comment2 => "comment2 COLLATE NOCASE",
            Self::Extra1 => "extra1 COLLATE NOCASE",
            Self::Extra2 => "extra2 COLLATE NOCASE",
            Self::Danceability => "danceability",
            Self::Popularity => "popularity",
            Self::Happiness => "happiness",
            Self::DateArchived => "date_archived",
            Self::Analyzed => crate::health::ANALYZED_SQL,
            Self::FileStatus => {
                "CASE WHEN t.date_archived IS NOT NULL THEN 3 WHEN t.missing = 1 THEN 2 \
                 WHEN EXISTS (SELECT 1 FROM track_check k WHERE k.track_id = t.id \
                 AND k.status != 'ok') THEN 1 ELSE 0 END"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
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
    /// Primary sort first; at most [`MAX_SORTS`] (extra entries are ignored).
    #[serde(default)]
    pub sort: Vec<SortSpec>,
    /// Free text; matched as prefix terms against title, artist, remixer, album, label, genre, comment.
    pub search: Option<String>,
    /// Which tracks: the whole library (default) or one list.
    #[serde(default)]
    pub source: ListSource,
}

/// What the grid shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ListSource {
    #[default]
    Library,
    /// A playlist (one row per entry, manual order by default), folder (tracks of the playlists in
    /// it) or smartlist (tracks matching its rules).
    List { id: f64 },
}

/// FROM clause, conditions and row identity for a [`ListSource`].
pub(crate) struct Scope {
    pub from: &'static str,
    /// Merged with the search filter: source conditions first.
    pub filter: Filter,
    /// Expression for [`TrackRow::entry`] (playlist position) or `NULL`.
    pub entry: &'static str,
    pub playlist: bool,
    /// The search's free-text condition: (index in `filter.conditions`, index of its FTS5 query
    /// in `filter.params`), for [`dense_search`].
    pub fts: Option<(usize, usize)>,
}

impl Scope {
    /// `ORDER BY` for the grid: a playlist with no sort keeps its manual order.
    ///
    /// A single-column sort of the library breaks ties by id in the *same direction*, so one
    /// index `(column, id)` serves both directions (migration 0008) and a page at a deep offset
    /// is an index walk instead of a sort. Playlists and multi-column sorts break ties ascending.
    pub(crate) fn order(&self, sort: &[SortSpec]) -> String {
        match (self.playlist, sort.is_empty()) {
            (true, true) => "pt.position".to_owned(),
            (true, false) => format!("{}, pt.position", order_by(sort)),
            (false, _) => match sort {
                [only] => {
                    let dir = if only.descending { "DESC" } else { "ASC" };
                    format!("{} {dir}, t.id {dir}", only.column.sql())
                }
                _ => order_by(sort),
            },
        }
    }
}

/// The query for a source + search.
pub(crate) fn scope(conn: &Connection, q: &TrackQuery) -> Result<Scope> {
    // No search still hides archived tracks (LIB-16): `parse("")` adds that condition.
    let search = crate::query::parse(q.search.as_deref().unwrap_or(""));
    let mut scope = Scope {
        from: "track t",
        filter: Filter::default(),
        entry: "NULL",
        playlist: false,
        fts: None,
    };
    if let ListSource::List { id } = q.source {
        if !(id.is_finite() && (1.0..=9_007_199_254_740_991.0).contains(&id) && id.fract() == 0.0) {
            return Err(DbError::Invalid("list not found"));
        }
        #[allow(clippy::cast_possible_truncation)] // checked: integral and within i64
        let id = id as i64;
        let kind: Option<String> = conn
            .prepare_cached("SELECT kind FROM playlist WHERE id = ?1 AND deleted_at IS NULL")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        match kind.as_deref() {
            Some("playlist") => {
                scope.from = "playlist_track pt JOIN track t ON t.id = pt.track_id";
                scope.entry = "pt.position";
                scope.playlist = true;
                scope
                    .filter
                    .conditions
                    .push("pt.playlist_id = ?".to_owned());
                scope.filter.params.push(SqlValue::Integer(id));
            }
            Some("folder") => {
                scope.filter.conditions.push(format!(
                    "t.id IN (SELECT track_id FROM playlist_track WHERE playlist_id IN ({}))",
                    crate::playlists::SUBTREE_PLAYLISTS
                ));
                scope.filter.params.push(SqlValue::Integer(id));
            }
            Some("smart") => {
                let (sql, params) =
                    crate::smart::compile_list(conn, id, &mut crate::smart::Compile::new(None))?;
                scope.filter.conditions.push(sql);
                scope.filter.params.extend(params);
            }
            _ => return Err(DbError::Invalid("list not found")),
        }
    }
    scope.fts = crate::query::free_text_slot(&search).map(|(cond, param)| {
        (
            cond + scope.filter.conditions.len(),
            param + scope.filter.params.len(),
        )
    });
    scope.filter.conditions.extend(search.conditions);
    scope.filter.params.extend(search.params);
    Ok(scope)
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
    pub color: Option<cf_core::color::TrackColor>,
    /// Custom tags (TAG-03), sorted by name.
    pub tags: Vec<crate::tags::TagChip>,
    pub remixer: Option<String>,
    pub album_artist: Option<String>,
    pub composer: Option<String>,
    pub grouping: Option<String>,
    pub comment: Option<String>,
    pub track_no: Option<u32>,
    pub energy: Option<u32>,
    pub sample_rate: Option<u32>,
    pub file_size: Option<f64>,
    /// Stored location (NFC, `/` separators).
    pub path: String,
    pub date_modified: f64,
    pub play_count: u32,
    pub last_played: Option<f64>,
    /// Position in the playlist being shown (0-based), when the grid shows a playlist.
    pub entry: Option<u32>,
    pub mix: Option<String>,
    pub producer: Option<String>,
    pub lyricist: Option<String>,
    pub publisher: Option<String>,
    pub comment2: Option<String>,
    pub extra1: Option<String>,
    pub extra2: Option<String>,
    pub danceability: Option<u32>,
    pub popularity: Option<u32>,
    pub happiness: Option<u32>,
    /// Epoch ms the track was archived at (LIB-16); `None` = live.
    pub date_archived: Option<f64>,
    /// Last decode check (LIB-20): `ok`, `corrupt`, `truncated`, `unreadable`, `timeout`;
    /// `None` = never checked.
    pub check_status: Option<String>,
    /// Analyzed by us, or carrying BPM and key (LIB-15 rule).
    pub analyzed: bool,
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
    /// Total duration of the rows matching the query, in ms (status bar, LIB-18).
    pub total_duration_ms: f64,
}

/// Everything the inspector shows and edits for one track (LIB-06).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackDetails {
    pub id: f64,
    pub path: String,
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
    pub year: Option<u32>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub bpm: Option<f64>,
    pub key: Option<String>,
    pub key_open: Option<String>,
    pub key_musical: Option<String>,
    pub rating: Option<u32>,
    pub energy: Option<u32>,
    pub color: Option<cf_core::color::TrackColor>,
    pub format: Option<String>,
    pub bitrate: Option<u32>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub channels: Option<u32>,
    pub duration_ms: Option<f64>,
    pub file_size: Option<f64>,
    pub date_added: f64,
    pub date_modified: f64,
    pub missing: bool,
    pub art: Option<String>,
    pub tags: Vec<crate::tags::TagChip>,
    pub mix: Option<String>,
    pub producer: Option<String>,
    pub lyricist: Option<String>,
    pub publisher: Option<String>,
    pub comment2: Option<String>,
    pub extra1: Option<String>,
    pub extra2: Option<String>,
    pub danceability: Option<u32>,
    pub popularity: Option<u32>,
    pub happiness: Option<u32>,
    pub date_archived: Option<f64>,
    /// Source and lock of each field that has one (SAFE-08).
    pub field_meta: Vec<crate::locks::FieldMetaInfo>,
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
    /// All fields of one track, or `None` if it doesn't exist.
    pub fn track_details(&self, id: i64) -> Result<Option<TrackDetails>> {
        self.read(|conn| {
            let sql = format!(
                "SELECT id, path, title, artist, remixer, album, album_artist, label, genre, composer,
                        grouping, comment, year, track_no, disc_no, bpm, key_camelot, key_open,
                        key_musical, rating, energy, color, format, bitrate, sample_rate, bit_depth,
                        channels, duration_ms, file_size, date_added, date_modified, missing,
                        nullif(art_sha, ''), {chips}, mix, producer, lyricist, publisher, comment2,
                        extra1, extra2, danceability, popularity, happiness, date_archived
                 FROM track t WHERE id = ?1",
                chips = crate::tags::CHIPS_SQL
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let mut rows = stmt.query_map([id], |r| {
                let u = |i: usize| -> rusqlite::Result<Option<u32>> {
                    Ok(r.get::<_, Option<i64>>(i)?
                        .and_then(|v| u32::try_from(v).ok()))
                };
                #[allow(clippy::cast_precision_loss)] // ids/ms/sizes stay far below 2^53
                let f = |v: i64| v as f64;
                Ok(TrackDetails {
                    id: f(r.get(0)?),
                    path: r.get(1)?,
                    title: r.get(2)?,
                    artist: r.get(3)?,
                    remixer: r.get(4)?,
                    album: r.get(5)?,
                    album_artist: r.get(6)?,
                    label: r.get(7)?,
                    genre: r.get(8)?,
                    composer: r.get(9)?,
                    grouping: r.get(10)?,
                    comment: r.get(11)?,
                    year: u(12)?,
                    track_no: u(13)?,
                    disc_no: u(14)?,
                    bpm: r.get(15)?,
                    key: r.get(16)?,
                    key_open: r.get(17)?,
                    key_musical: r.get(18)?,
                    rating: u(19)?,
                    energy: u(20)?,
                    color: color(r.get(21)?),
                    format: r.get(22)?,
                    bitrate: u(23)?,
                    sample_rate: u(24)?,
                    bit_depth: u(25)?,
                    channels: u(26)?,
                    duration_ms: r.get::<_, Option<i64>>(27)?.map(f),
                    file_size: r.get::<_, Option<i64>>(28)?.map(f),
                    date_added: f(r.get(29)?),
                    date_modified: f(r.get(30)?),
                    missing: r.get::<_, i64>(31)? != 0,
                    art: r.get(32)?,
                    tags: crate::tags::parse_chips(r.get(33)?),
                    mix: r.get(34)?,
                    producer: r.get(35)?,
                    lyricist: r.get(36)?,
                    publisher: r.get(37)?,
                    comment2: r.get(38)?,
                    extra1: r.get(39)?,
                    extra2: r.get(40)?,
                    danceability: u(41)?,
                    popularity: u(42)?,
                    happiness: u(43)?,
                    date_archived: r.get::<_, Option<i64>>(44)?.map(f),
                    field_meta: Vec::new(),
                })
            })?;
            let details = rows.next().transpose()?;
            drop(rows);
            details
                .map(|mut d| {
                    d.field_meta = crate::locks::field_meta(conn, id)?;
                    Ok(d)
                })
                .transpose()
        })
    }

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
        self.read(|conn| {
            // One snapshot for the count, the id window and the rows (WAL: a write between the
            // statements must not shift the window against the rows).
            let snapshot = conn.unchecked_transaction()?;
            let scope = scope(conn, q)?;
            // Same rows, same order: only how the free-text match is evaluated changes.
            let dense = dense_search(conn, &scope)?;
            let run = dense.as_ref().unwrap_or(&scope);
            let (total, total_duration_ms) = self.count_cached(conn, &scope, run)?;
            let rows = rows(conn, q, run)?;
            let missing: i64 = conn
                .prepare_cached(
                    "SELECT count(*) FROM track WHERE missing = 1 AND date_archived IS NULL",
                )?
                .query_row([], |r| r.get(0))?;
            snapshot.finish()?;
            Ok(TrackPage {
                total,
                offset: q.offset,
                rows,
                missing: u32::try_from(missing).unwrap_or(u32::MAX),
                total_duration_ms,
            })
        })
    }

    /// Grid type-ahead (UX.md §2): the position, in this list and order, of the first row whose
    /// `column` value starts with `prefix` (case-insensitive for ASCII, numbers as text), or
    /// `None`. One window-function query over the whole list, so the jump lands on the true first
    /// match even when its page isn't loaded.
    pub fn type_ahead(
        &self,
        q: &TrackQuery,
        column: TrackColumn,
        prefix: &str,
    ) -> Result<Option<u32>> {
        if prefix.is_empty() || prefix.chars().count() > 64 {
            return Err(DbError::Invalid("prefix length out of range"));
        }
        let mut pattern = String::with_capacity(prefix.len() + 1);
        for c in prefix.chars() {
            // `!` is the LIKE escape character.
            if matches!(c, '%' | '_' | '!') {
                pattern.push('!');
            }
            pattern.push(c);
        }
        pattern.push('%');
        self.read(|conn| {
            let scope = scope(conn, q)?;
            let order = scope.order(&q.sort);
            // `column.sql()` and `order` come from closed enums: safe to interpolate.
            let sql = format!(
                "SELECT pos FROM (SELECT ({expr}) AS v, row_number() OVER (ORDER BY {order}) - 1 AS pos \
                 FROM {from} {filter}) WHERE v LIKE ? ESCAPE '!' ORDER BY pos LIMIT 1",
                expr = column.sql(),
                from = scope.from,
                filter = scope.filter.where_clause(),
            );
            let mut params = scope.filter.params.clone();
            params.push(SqlValue::Text(pattern));
            let pos: Option<i64> = conn
                .prepare_cached(&sql)?
                .query_row(params_from_iter(params), |r| r.get(0))
                .optional()?;
            Ok(pos.and_then(|p| u32::try_from(p).ok()))
        })
    }

    /// Summed duration (ms) of the given tracks (the selection in the status bar).
    pub fn tracks_duration(&self, ids: &[i64]) -> Result<f64> {
        if ids.len() > crate::edit::MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("too many tracks"));
        }
        let json = serde_json::to_string(ids)?;
        self.read(|conn| {
            // `total()` is always REAL (and never overflows): read it as f64.
            let ms: f64 = conn
                .prepare_cached(
                    "SELECT total(duration_ms) FROM track
                     WHERE id IN (SELECT value FROM json_each(?1))",
                )?
                .query_row([&json], |r| r.get(0))?;
            Ok(ms)
        })
    }
}

/// Stored RGB → palette color (arbitrary imported colors snap to the nearest).
fn color(rgb: Option<i64>) -> Option<cf_core::color::TrackColor> {
    rgb.and_then(|v| u32::try_from(v).ok())
        .map(cf_core::color::TrackColor::nearest)
}

/// `ORDER BY` for the grid's sort (closed column set), ties broken by id.
pub(crate) fn order_by(sort: &[SortSpec]) -> String {
    let mut parts: Vec<String> = sort
        .iter()
        .take(MAX_SORTS)
        .map(|s| {
            format!(
                "{} {}",
                s.column.sql(),
                if s.descending { "DESC" } else { "ASC" }
            )
        })
        .collect();
    parts.push("t.id".to_owned());
    parts.join(", ")
}

/// The last grid query's totals: every window of one scroll asks the same count, which for a
/// broad search or smartlist is the slowest part of a page.
#[derive(Debug, Default)]
pub(crate) struct CountCache {
    /// `Db::generation` the totals were read at, and the query they belong to.
    entry: Option<(u64, String, (u32, f64))>,
}

impl Db {
    /// [`count`] of `run`, reused while no write has committed since and the query text and
    /// values of `scope` (the same query before [`dense_search`]) match. Queries that depend on
    /// the clock (smartlist "this week", "added in the last N days") are never cached.
    fn count_cached(&self, conn: &Connection, scope: &Scope, run: &Scope) -> Result<(u32, f64)> {
        let key = format!(
            "{}|{}|{:?}",
            scope.from,
            scope.filter.where_clause(),
            scope.filter.params
        );
        if key.contains("'now'") || key.contains("unixepoch()") {
            return count(conn, run);
        }
        // Read the generation before the query: a commit that lands meanwhile makes the stored
        // stamp older than the data, which only invalidates sooner.
        let generation = self.generation.load(Ordering::SeqCst);
        {
            let cache = self
                .count_cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((g, k, totals)) = &cache.entry
                && *g == generation
                && *k == key
            {
                return Ok(*totals);
            }
        }
        let totals = count(conn, run)?;
        *self
            .count_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = CountCache {
            entry: Some((generation, key, totals)),
        };
        Ok(totals)
    }
}

/// Rows matching the scope and their total duration (ms), in one query.
fn count(conn: &Connection, scope: &Scope) -> Result<(u32, f64)> {
    // The unfiltered library (the common page) and a broad search of it: count the live tracks
    // from a covering index (`duration_ms` + rowid) instead of reading the table (the planner
    // doesn't pick it on its own).
    let conditions = &scope.filter.conditions;
    let plain = scope.from == "track t"
        && conditions.iter().any(|c| c == crate::query::LIVE_SQL)
        && conditions
            .iter()
            .all(|c| c == crate::query::LIVE_SQL || c == ID_SET_SQL);
    let generic = || {
        format!(
            "SELECT count(*), total(t.duration_ms) FROM {} {}",
            scope.from,
            scope.filter.where_clause()
        )
    };
    let run = |sql: &str| -> Result<(i64, f64)> {
        // `total()` is always REAL (and never overflows): read it as f64.
        Ok(conn
            .prepare_cached(sql)?
            .query_row(params_from_iter(scope.filter.params.iter()), |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?)
    };
    let (n, ms) = if plain {
        // A library missing the V8 index (tampered DB) falls back to the plain query.
        run(&format!(
            "SELECT count(*), total(t.duration_ms) FROM track t INDEXED BY track_live_duration {}",
            scope.filter.where_clause()
        ))
        .or_else(|_| run(&generic()))?
    } else {
        run(&generic())?
    };
    Ok((u32::try_from(n).unwrap_or(u32::MAX), ms))
}

/// Probe of a track-id bitset (see [`dense_search`]): `cf_id_in(bits, id)`.
const ID_SET_SQL: &str = "cf_id_in(?, t.id)";
/// A search matching fewer than 1 in this many tracks keeps the plain `IN (FTS)` query: looking
/// up its few rows beats a pass over the whole library.
const DENSE_SHARE: i64 = 10;
/// Largest track id a bitset is built for (1 MiB); past it, the plain query.
const MAX_SET_ID: i64 = 1 << 23;

/// Registers `cf_id_in(bits, id)`: whether bit `id` is set in the blob `bits` (LSB first).
/// Anything else (not a blob, not an integer, out of range) is `false`. Direct use only: schema
/// objects (triggers, views) can't call it.
pub(crate) fn register_id_set(conn: &Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    use rusqlite::types::ValueRef;
    conn.create_scalar_function(
        "cf_id_in",
        2,
        FunctionFlags::SQLITE_UTF8
            | FunctionFlags::SQLITE_DETERMINISTIC
            | FunctionFlags::SQLITE_DIRECTONLY,
        |ctx| {
            let (ValueRef::Blob(bits), ValueRef::Integer(id)) = (ctx.get_raw(0), ctx.get_raw(1))
            else {
                return Ok(false);
            };
            Ok(usize::try_from(id).is_ok_and(|i| {
                bits.get(i / 8)
                    .is_some_and(|byte| byte & (1 << (i % 8)) != 0)
            }))
        },
    )
}

/// A broad free-text search (the first keys of a word match much of the library) evaluated once:
/// the FTS5 query runs here into a bitset of track ids, and the scope's `IN (FTS)` condition
/// becomes a probe of it, so the count and the window walk an index instead of running the
/// match twice and looking up every matching row. Same snapshot, same set: identical rows and
/// totals. `None` keeps the scope as is (no free text, a narrow match, odd ids).
fn dense_search(conn: &Connection, scope: &Scope) -> Result<Option<Scope>> {
    let Some((at, param)) = scope.fts else {
        return Ok(None);
    };
    let Some(SqlValue::Text(term)) = scope.filter.params.get(param) else {
        return Ok(None);
    };
    let (min_id, max_id): (Option<i64>, Option<i64>) = conn
        // Two subqueries: `min` and `max` together in one SELECT scan the table.
        .prepare_cached("SELECT (SELECT min(id) FROM track), (SELECT max(id) FROM track)")?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (Some(min_id), Some(max_id)) = (min_id, max_id) else {
        return Ok(None);
    };
    if min_id < 0 || max_id > MAX_SET_ID {
        return Ok(None);
    }
    let Ok(len) = usize::try_from(max_id / 8 + 1) else {
        return Ok(None);
    };
    let mut bits = vec![0u8; len];
    let mut hits: i64 = 0;
    let mut stmt = conn.prepare_cached("SELECT rowid FROM track_fts WHERE track_fts MATCH ?1")?;
    let mut matched = stmt.query([term])?;
    while let Some(row) = matched.next()? {
        // Track ids are within [min, max]: an index entry outside can't match a row anyway.
        let Ok(id) = usize::try_from(row.get::<_, i64>(0)?) else {
            continue;
        };
        if let Some(byte) = bits.get_mut(id / 8) {
            *byte |= 1 << (id % 8);
            hits += 1;
        }
    }
    if hits * DENSE_SHARE < max_id - min_id + 1 {
        return Ok(None);
    }
    let mut filter = scope.filter.clone();
    let (Some(slot_sql), Some(slot_arg)) =
        (filter.conditions.get_mut(at), filter.params.get_mut(param))
    else {
        return Ok(None);
    };
    ID_SET_SQL.clone_into(slot_sql);
    *slot_arg = SqlValue::Blob(bits);
    Ok(Some(Scope {
        from: scope.from,
        filter,
        entry: scope.entry,
        playlist: scope.playlist,
        fts: None,
    }))
}

/// The grid window: ids (and playlist positions) first, from the narrowest index that gives the
/// order, then the full rows of just those ids. `OFFSET` therefore skips index entries, not rows
/// with their tag/check sub-selects.
fn rows(conn: &Connection, q: &TrackQuery, scope: &Scope) -> Result<Vec<TrackRow>> {
    let order = scope.order(&q.sort);
    let filter = &scope.filter;
    let sql = format!(
        "SELECT t.id, {entry} FROM {from} {} ORDER BY {order} LIMIT ? OFFSET ?",
        filter.where_clause(),
        entry = scope.entry,
        from = scope.from,
    );
    let mut params: Vec<SqlValue> = filter.params.clone();
    params.push(SqlValue::Integer(i64::from(q.limit.min(MAX_PAGE))));
    params.push(SqlValue::Integer(i64::from(q.offset)));
    let page: Vec<(i64, Option<i64>)> = conn
        .prepare_cached(&sql)?
        .query_map(params_from_iter(params), |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    if page.is_empty() {
        return Ok(Vec::new());
    }
    let ids = serde_json::to_string(&page.iter().map(|p| p.0).collect::<Vec<_>>())?;
    let mut rows = rows_of(conn, &ids)?;
    // One row per id in the window (a playlist may repeat a track): same order as `page`.
    for (row, (_, entry)) in rows.iter_mut().zip(&page) {
        row.entry = entry.and_then(|v| u32::try_from(v).ok());
    }
    Ok(rows)
}

/// Full rows for a JSON array of ids, in array order (repeats repeat).
fn rows_of(conn: &Connection, ids: &str) -> Result<Vec<TrackRow>> {
    let sql = format!(
        "SELECT t.id, t.title, t.artist, t.album, t.genre, t.label, t.bpm, t.key_camelot,
                t.duration_ms, t.bitrate, t.year, t.rating, t.format, t.date_added, t.missing,
                nullif(t.art_sha, ''), t.color, {chips}, t.remixer, t.album_artist, t.composer,
                t.grouping, t.comment, t.track_no, t.energy, t.sample_rate, t.file_size, t.path,
                t.date_modified, t.play_count, t.last_played, NULL, t.mix, t.producer, t.lyricist,
                t.publisher, t.comment2, t.extra1, t.extra2, t.danceability, t.popularity,
                t.happiness, t.date_archived,
                (SELECT k.status FROM track_check k WHERE k.track_id = t.id), {analyzed}
         FROM json_each(?1) j CROSS JOIN track t ON t.id = j.value ORDER BY j.key",
        chips = crate::tags::CHIPS_SQL,
        analyzed = crate::health::ANALYZED_SQL,
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([ids], |r| {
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
            color: color(r.get(16)?),
            tags: crate::tags::parse_chips(r.get(17)?),
            remixer: r.get(18)?,
            album_artist: r.get(19)?,
            composer: r.get(20)?,
            grouping: r.get(21)?,
            comment: r.get(22)?,
            track_no: opt_u32(23)?,
            energy: opt_u32(24)?,
            sample_rate: opt_u32(25)?,
            file_size: r.get::<_, Option<i64>>(26)?.map(as_f64),
            path: r.get(27)?,
            date_modified: as_f64(r.get(28)?),
            play_count: opt_u32(29)?.unwrap_or(0),
            last_played: r.get::<_, Option<i64>>(30)?.map(as_f64),
            entry: opt_u32(31)?,
            mix: r.get(32)?,
            producer: r.get(33)?,
            lyricist: r.get(34)?,
            publisher: r.get(35)?,
            comment2: r.get(36)?,
            extra1: r.get(37)?,
            extra2: r.get(38)?,
            danceability: opt_u32(39)?,
            popularity: opt_u32(40)?,
            happiness: opt_u32(41)?,
            date_archived: r.get::<_, Option<i64>>(42)?.map(as_f64),
            check_status: r.get(43)?,
            analyzed: r.get::<_, i64>(44)? != 0,
        })
    })?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use rusqlite::params;

    use super::*;

    /// The bitset path (PERF-01) gives exactly the rows, order and totals of the plain
    /// `IN (FTS)` query, for dense and narrow matches, sorts, offsets and other conditions.
    #[test]
    fn dense_search_matches_plain_query() {
        let dir = std::env::temp_dir().join(format!("cf-db-dense-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lib.db");
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        db.write(|tx| {
            const TITLES: [&str; 5] = ["Bass Line", "Deep Blue", "Echo", "bolt", "Zebra"];
            for i in 0..400_i64 {
                tx.execute(
                    "INSERT INTO track (path, path_lc, title, artist, duration_ms, bpm,
                       date_added, date_modified, date_archived)
                     VALUES (?1, ?1, ?2, ?3, ?4, ?5, 0, 0, ?6)",
                    params![
                        format!("/m/{i}.mp3"),
                        TITLES[usize::try_from(i % 5).unwrap()],
                        format!("Artist {}", i % 7),
                        1000 + i,
                        120 + i % 9,
                        (i % 11 == 0).then_some(1_i64),
                    ],
                )?;
            }
            Ok(())
        })
        .unwrap();
        let sorts = [
            vec![],
            vec![SortSpec {
                column: TrackColumn::Title,
                descending: false,
            }],
            vec![SortSpec {
                column: TrackColumn::Bpm,
                descending: true,
            }],
        ];
        let mut dense_used = 0;
        for search in [
            "b",
            "bo",
            "zeb",
            "b bpm:121-125",
            "b is:archived",
            "-e b",
            "q",
        ] {
            for sort in &sorts {
                for offset in [0, 37, 390] {
                    let q = TrackQuery {
                        offset,
                        limit: 50,
                        sort: sort.clone(),
                        search: Some(search.to_owned()),
                        source: ListSource::Library,
                    };
                    let (plain, dense) = db
                        .read(|conn| {
                            let s = scope(conn, &q)?;
                            let d = dense_search(conn, &s)?;
                            let ids = |r: Vec<TrackRow>| r.iter().map(|r| r.id).collect::<Vec<_>>();
                            let plain = (count(conn, &s)?, ids(rows(conn, &q, &s)?));
                            let dense = d
                                .map(|d| {
                                    Ok::<_, DbError>((count(conn, &d)?, ids(rows(conn, &q, &d)?)))
                                })
                                .transpose()?;
                            Ok((plain, dense))
                        })
                        .unwrap();
                    if let Some(dense) = dense {
                        dense_used += 1;
                        assert_eq!(dense, plain, "{search} {sort:?} {offset}");
                    }
                    let page = db.track_page(&q).unwrap();
                    let got: Vec<f64> = page.rows.iter().map(|r| r.id).collect();
                    assert_eq!(((page.total, page.total_duration_ms), got), plain);
                }
            }
        }
        assert!(dense_used > 0);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! Storage of the broken-file scan (LIB-20): the last decode check of each track, the skip list
//! for unchanged files and the report. The decoding itself lives in `cf-audio`.

use std::collections::HashMap;

use rusqlite::params;
use serde::Serialize;
use specta::Type;

use crate::{Db, DbError, Result};

/// Most checks one call may store.
const MAX_CHECKS: usize = 200_000;
/// Most report rows returned.
const MAX_REPORT: u32 = 10_000;

/// Outcome of decoding one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    Corrupt,
    Truncated,
    Unreadable,
    Timeout,
}

impl CheckStatus {
    /// The stored string (the CHECK set of `track_check.status`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Corrupt => "corrupt",
            Self::Truncated => "truncated",
            Self::Unreadable => "unreadable",
            Self::Timeout => "timeout",
        }
    }
}

/// One check result to store.
#[derive(Debug, Clone)]
pub struct TrackCheck {
    pub track_id: i64,
    pub status: CheckStatus,
    /// Short machine code, never a path or raw OS error.
    pub detail: Option<String>,
    pub decoded_ms: Option<i64>,
    /// File size and mtime at the time of the check (to skip unchanged files next time).
    pub checked_size: Option<i64>,
    pub checked_mtime: Option<i64>,
    pub at: i64,
}

/// Tracks per status.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatusCount {
    pub status: String,
    pub count: u32,
}

/// One non-ok track of the report.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrokenRow {
    pub id: f64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub status: String,
    pub detail: Option<String>,
}

/// The "Find broken tracks" report.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrokenReport {
    /// Count per status, `ok` included (statuses with no tracks are left out).
    pub counts: Vec<StatusCount>,
    /// Non-ok tracks, worst first, capped by the `limit` asked for.
    pub rows: Vec<BrokenRow>,
}

impl Db {
    /// Stores (replaces) the checks in one transaction. Checks of tracks that no longer exist are
    /// skipped. Returns how many were stored.
    pub fn upsert_checks(&self, checks: &[TrackCheck]) -> Result<usize> {
        if checks.len() > MAX_CHECKS {
            return Err(DbError::Invalid("too many checks"));
        }
        self.write(|tx| {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO track_check
                   (track_id, status, detail, decoded_ms, checked_size, checked_mtime, at)
                 SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7 WHERE EXISTS (SELECT 1 FROM track WHERE id = ?1)
                 ON CONFLICT(track_id) DO UPDATE SET
                   status = excluded.status, detail = excluded.detail,
                   decoded_ms = excluded.decoded_ms, checked_size = excluded.checked_size,
                   checked_mtime = excluded.checked_mtime, at = excluded.at",
            )?;
            let mut n = 0;
            for c in checks {
                n += stmt.execute(params![
                    c.track_id,
                    c.status.as_str(),
                    c.detail,
                    c.decoded_ms,
                    c.checked_size,
                    c.checked_mtime,
                    c.at
                ])?;
            }
            Ok(n)
        })
    }

    /// `id → (size, mtime)` of the given tracks that were checked `ok` (with a recorded size and
    /// mtime): files the scan may skip when they still match.
    pub fn checks_to_skip(&self, ids: &[i64]) -> Result<HashMap<i64, (i64, i64)>> {
        if ids.len() > MAX_CHECKS {
            return Err(DbError::Invalid("too many tracks"));
        }
        let json = serde_json::to_string(ids)?;
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT track_id, checked_size, checked_mtime FROM track_check
                 WHERE status = 'ok' AND checked_size IS NOT NULL AND checked_mtime IS NOT NULL
                   AND track_id IN (SELECT value FROM json_each(?1))",
            )?;
            let rows = stmt.query_map([&json], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            rows.collect::<std::result::Result<HashMap<_, _>, _>>()
                .map_err(Into::into)
        })
    }

    /// Counts per status and up to `limit` non-ok tracks.
    pub fn broken_report(&self, limit: u32) -> Result<BrokenReport> {
        let limit = limit.min(MAX_REPORT);
        self.read(|conn| {
            let counts = {
                let mut stmt = conn.prepare_cached(
                    "SELECT status, count(*) FROM track_check GROUP BY status ORDER BY status",
                )?;
                let rows = stmt.query_map([], |r| {
                    Ok(StatusCount {
                        status: r.get(0)?,
                        count: u32::try_from(r.get::<_, i64>(1)?).unwrap_or(u32::MAX),
                    })
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            let rows = {
                let mut stmt = conn.prepare_cached(
                    "SELECT t.id, t.title, t.artist, k.status, k.detail
                     FROM track_check k JOIN track t ON t.id = k.track_id
                     WHERE k.status != 'ok'
                     ORDER BY k.status, t.artist COLLATE NOCASE, t.title COLLATE NOCASE, t.id
                     LIMIT ?1",
                )?;
                let rows = stmt.query_map([limit], |r| {
                    #[allow(clippy::cast_precision_loss)] // rowids stay far below 2^53
                    let id = r.get::<_, i64>(0)? as f64;
                    Ok(BrokenRow {
                        id,
                        title: r.get(1)?,
                        artist: r.get(2)?,
                        status: r.get(3)?,
                        detail: r.get(4)?,
                    })
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            Ok(BrokenReport { counts, rows })
        })
    }
}

//! Library health (LIB-15): the counts behind the home page, and the items the user snoozed or
//! dismissed. Which counts become "fix now" or "suggestions" is decided by the UI.

use std::collections::BTreeMap;

use crate::{Db, Result};

/// One week, for "added this week" and the default snooze.
pub const WEEK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

const HIDDEN_KEY: &str = "health_hidden";

/// Tracks counted as analyzed: analyzed by us, or carrying BPM and key from tags/an import.
/// Same rule as the `is:analyzed` search flag (`query.rs`).
pub(crate) const ANALYZED_SQL: &str =
    "(t.analyzed_at IS NOT NULL OR (t.bpm IS NOT NULL AND t.key_camelot IS NOT NULL))";

/// Counts for the health page. Tracks only count when present in the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HealthCounts {
    pub tracks: u32,
    pub added_week: u32,
    pub missing: u32,
    pub unanalyzed: u32,
    pub no_cues: u32,
    /// Playlists (not folders or smartlists, not in "Recently deleted") with no entries.
    pub empty_playlists: u32,
    /// Distinct non-empty genres (case-insensitive).
    pub genres: u32,
}

impl Db {
    pub fn health_counts(&self, now_ms: i64) -> Result<HealthCounts> {
        self.read(|conn| {
            let sql = format!(
                "SELECT count(*),
                        count(*) FILTER (WHERE t.date_added >= ?1),
                        count(*) FILTER (WHERE t.missing = 1),
                        count(*) FILTER (WHERE NOT {ANALYZED_SQL}),
                        count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM cue c WHERE c.track_id = t.id)),
                        (SELECT count(*) FROM playlist p
                          WHERE p.kind = 'playlist' AND p.deleted_at IS NULL
                            AND NOT EXISTS (SELECT 1 FROM playlist_track pt WHERE pt.playlist_id = p.id)),
                        (SELECT count(DISTINCT lower(trim(genre))) FROM track
                          WHERE trim(coalesce(genre, '')) != '' AND date_archived IS NULL)
                 FROM track t WHERE t.date_archived IS NULL"
            );
            let n = |v: i64| u32::try_from(v).unwrap_or(u32::MAX);
            conn.prepare_cached(&sql)?
                .query_row([now_ms - WEEK_MS], |r| {
                    Ok(HealthCounts {
                        tracks: n(r.get(0)?),
                        added_week: n(r.get(1)?),
                        missing: n(r.get(2)?),
                        unanalyzed: n(r.get(3)?),
                        no_cues: n(r.get(4)?),
                        empty_playlists: n(r.get(5)?),
                        genres: n(r.get(6)?),
                    })
                })
                .map_err(Into::into)
        })
    }

    /// Hidden health items: `item → hidden until (epoch ms; i64::MAX = dismissed)`. Item names
    /// come from the caller's closed set; unknown names are kept but never shown.
    pub fn health_hidden(&self) -> Result<BTreeMap<String, i64>> {
        self.read(|conn| {
            let raw: Option<String> = conn
                .prepare_cached("SELECT value FROM setting WHERE key = ?1")?
                .query_row([HIDDEN_KEY], |r| r.get(0))
                .ok();
            // A malformed value (hand-edited DB) just means nothing is hidden.
            Ok(raw
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default())
        })
    }

    /// Hides `item` until `until_ms` (`None` = show it again). Expired entries are dropped.
    pub fn set_health_hidden(&self, item: &str, until_ms: Option<i64>, now_ms: i64) -> Result<()> {
        let mut hidden = self.health_hidden()?;
        hidden.retain(|_, until| *until > now_ms);
        match until_ms {
            Some(until) => hidden.insert(item.to_owned(), until),
            None => hidden.remove(item),
        };
        self.save_health_hidden(&hidden)
    }

    /// Shows every snoozed and dismissed item again (SYS-11 "reset dismissed items").
    pub fn clear_health_hidden(&self) -> Result<()> {
        self.save_health_hidden(&BTreeMap::new())
    }

    fn save_health_hidden(&self, hidden: &BTreeMap<String, i64>) -> Result<()> {
        let json = serde_json::to_string(hidden)?;
        self.write(|tx| {
            tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [HIDDEN_KEY, json.as_str()],
            )?;
            Ok(())
        })
    }
}

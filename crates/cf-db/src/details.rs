//! "Details" of one undo batch (LIB-25): what changed, per track field, read from `edit_log`.

use serde::Serialize;
use specta::Type;

use crate::{Db, Result};

/// Most entries one page may return.
pub const MAX_DETAILS: u32 = 500;

/// One track field change.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DetailEntry {
    pub track_id: f64,
    pub title: Option<String>,
    pub artist: Option<String>,
    /// The `track` column.
    pub field: String,
    /// JSON text of the value before.
    pub old: String,
    /// JSON text of the value after.
    pub new: String,
}

/// Changes to something other than a track field, summarized.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OtherChange {
    /// `track_tag`, `playlist`, `field_lock`, …
    pub entity: String,
    pub count: u32,
}

/// A page of a batch's changes.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BatchDetails {
    /// Track field changes in the batch, in total.
    pub total: u32,
    pub entries: Vec<DetailEntry>,
    pub other: Vec<OtherChange>,
}

impl Db {
    /// Track field changes of a batch, `offset`/`limit` (at most [`MAX_DETAILS`]) in log order,
    /// plus a count per other kind of change.
    pub fn history_details(&self, batch_id: i64, offset: u32, limit: u32) -> Result<BatchDetails> {
        let limit = limit.min(MAX_DETAILS);
        self.read(|conn| {
            let total: i64 = conn
                .prepare_cached(
                    "SELECT count(*) FROM edit_log WHERE batch_id = ?1 AND entity = 'track'",
                )?
                .query_row([batch_id], |r| r.get(0))?;
            let entries = {
                let mut stmt = conn.prepare_cached(
                    "SELECT l.entity_id, t.title, t.artist, l.field, l.old, l.new
                     FROM edit_log l LEFT JOIN track t ON t.id = l.entity_id
                     WHERE l.batch_id = ?1 AND l.entity = 'track'
                     ORDER BY l.id LIMIT ?2 OFFSET ?3",
                )?;
                let rows = stmt.query_map(rusqlite::params![batch_id, limit, offset], |r| {
                    #[allow(clippy::cast_precision_loss)] // rowids stay far below 2^53
                    let track_id = r.get::<_, i64>(0)? as f64;
                    Ok(DetailEntry {
                        track_id,
                        title: r.get(1)?,
                        artist: r.get(2)?,
                        field: r.get(3)?,
                        old: r.get(4)?,
                        new: r.get(5)?,
                    })
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            let other = {
                let mut stmt = conn.prepare_cached(
                    "SELECT entity, count(*) FROM edit_log
                     WHERE batch_id = ?1 AND entity != 'track' GROUP BY entity ORDER BY entity",
                )?;
                let rows = stmt.query_map([batch_id], |r| {
                    Ok(OtherChange {
                        entity: r.get(0)?,
                        count: u32::try_from(r.get::<_, i64>(1)?).unwrap_or(u32::MAX),
                    })
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            Ok(BatchDetails {
                total: u32::try_from(total).unwrap_or(u32::MAX),
                entries,
                other,
            })
        })
    }
}

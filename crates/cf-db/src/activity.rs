//! What the inspector's Cues, Playlists, History and Sync tabs show for one track (LIB-06).

use serde::Serialize;
use serde_json::Value as Json;
use specta::Type;

use crate::{Db, Result};

/// Entries returned per list (the inspector is a summary, not a report).
const LIMIT: i64 = 200;

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CueInfo {
    /// `hot`, `memory`, `loop`, `fade_in`, `fade_out`, `load`.
    pub kind: String,
    pub slot: Option<u32>,
    pub start_ms: f64,
    pub end_ms: Option<f64>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EditEntry {
    /// UTC epoch ms.
    pub at: f64,
    /// i18n key of the action (`history.edit`, `history.tag`, `history.relocate`).
    pub label: String,
    /// Track column, or `tag` for a tag added/removed.
    pub field: String,
    /// Display text of the old/new value (`None` = empty). For tags: the tag name when it was
    /// added (`new`) or removed (`old`).
    pub old: Option<String>,
    pub new: Option<String>,
    pub undone: bool,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AppLinkInfo {
    pub app: String,
    pub external_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackActivity {
    pub cues: Vec<CueInfo>,
    pub playlists: Vec<String>,
    pub edits: Vec<EditEntry>,
    pub links: Vec<AppLinkInfo>,
}

/// A logged JSON value as text: strings without quotes, null as `None`.
fn display(raw: &str) -> Option<String> {
    match serde_json::from_str::<Json>(raw) {
        Ok(Json::Null) | Err(_) => None,
        Ok(Json::String(s)) => Some(s),
        Ok(other) => Some(other.to_string()),
    }
}

impl Db {
    pub fn track_activity(&self, id: i64) -> Result<TrackActivity> {
        self.read(|conn| {
            let cues = conn
                .prepare_cached(
                    "SELECT kind, slot, start_ms, end_ms, label FROM cue WHERE track_id = ?1
                     ORDER BY start_ms LIMIT ?2",
                )?
                .query_map(rusqlite::params![id, LIMIT], |r| {
                    Ok(CueInfo {
                        kind: r.get(0)?,
                        slot: r
                            .get::<_, Option<i64>>(1)?
                            .and_then(|v| u32::try_from(v).ok()),
                        start_ms: r.get(2)?,
                        end_ms: r.get(3)?,
                        label: r.get(4)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let playlists = conn
                .prepare_cached(
                    "SELECT p.name FROM playlist_track pt JOIN playlist p ON p.id = pt.playlist_id
                     WHERE pt.track_id = ?1 AND p.deleted_at IS NULL
                     GROUP BY p.id ORDER BY p.name COLLATE NOCASE LIMIT ?2",
                )?
                .query_map(rusqlite::params![id, LIMIT], |r| r.get(0))?
                .collect::<std::result::Result<Vec<String>, _>>()?;
            #[allow(clippy::cast_precision_loss)] // timestamps stay far below 2^53
            let edits = conn
                .prepare_cached(
                    "SELECT b.at, b.label, l.entity, l.field, l.old, l.new, b.undone, g.name
                     FROM edit_log l JOIN edit_batch b ON b.id = l.batch_id
                     LEFT JOIN tag g ON l.entity = 'track_tag' AND g.id = CAST(l.field AS INTEGER)
                     WHERE l.entity_id = ?1 AND l.entity IN ('track', 'track_tag')
                     ORDER BY l.id DESC LIMIT ?2",
                )?
                .query_map(rusqlite::params![id, LIMIT], |r| {
                    let entity: String = r.get(2)?;
                    let (old, new): (String, String) = (r.get(4)?, r.get(5)?);
                    let undone = r.get::<_, i64>(6)? != 0;
                    Ok(if entity == "track_tag" {
                        let name: Option<String> = r.get(7)?;
                        let added = new == "true";
                        EditEntry {
                            at: r.get::<_, i64>(0)? as f64,
                            label: r.get(1)?,
                            field: "tag".into(),
                            old: if added { None } else { name.clone() },
                            new: if added { name } else { None },
                            undone,
                        }
                    } else {
                        EditEntry {
                            at: r.get::<_, i64>(0)? as f64,
                            label: r.get(1)?,
                            field: r.get(3)?,
                            old: display(&old),
                            new: display(&new),
                            undone,
                        }
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let links = conn
                .prepare_cached(
                    "SELECT app, external_id FROM app_link WHERE track_id = ?1 ORDER BY app",
                )?
                .query_map([id], |r| {
                    Ok(AppLinkInfo {
                        app: r.get(0)?,
                        external_id: r.get(1)?,
                    })
                })?
                .collect::<std::result::Result<Vec<_>, _>>()?;
            Ok(TrackActivity {
                cues,
                playlists,
                edits,
                links,
            })
        })
    }
}

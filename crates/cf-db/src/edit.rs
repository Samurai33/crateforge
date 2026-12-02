//! Tag edits from the UI (TAG-01). The webview names a field from [`EditField`] — a closed set that
//! never includes the file location or derived flags — and sends text; parsing and validation
//! happen here. Every edit is one undoable batch.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;

use crate::{
    Db, DbError, Result,
    history::{Batch, FieldSource, LockPolicy, TrackField},
};

/// Undo label of an edit (i18n key).
pub const EDIT_LABEL: &str = "history.edit";
/// Most tracks one edit may touch (bulk edit, TAG-01).
pub const MAX_EDIT_TRACKS: usize = 200_000;
const MAX_TEXT: usize = 512;
const MAX_COMMENT: usize = 2048;

/// Fields the UI may edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditField {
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
    Mix,
    Producer,
    Lyricist,
    Publisher,
    Comment2,
    Extra1,
    Extra2,
    Year,
    TrackNo,
    DiscNo,
    Bpm,
    /// Any notation; stored as Camelot + Open Key + musical.
    Key,
    Rating,
    Energy,
    /// LIB-17 score, 1..=10 like energy.
    Danceability,
    Popularity,
    Happiness,
    /// A color name (`red`, `blue`…; `cf_core::color`), stored as RGB.
    Color,
}

impl EditField {
    pub fn is_text(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Artist
                | Self::Remixer
                | Self::Album
                | Self::AlbumArtist
                | Self::Label
                | Self::Genre
                | Self::Composer
                | Self::Grouping
                | Self::Comment
                | Self::Mix
                | Self::Producer
                | Self::Lyricist
                | Self::Publisher
                | Self::Comment2
                | Self::Extra1
                | Self::Extra2
        )
    }

    pub(crate) fn track_field(self) -> TrackField {
        match self {
            Self::Title => TrackField::Title,
            Self::Artist => TrackField::Artist,
            Self::Remixer => TrackField::Remixer,
            Self::Album => TrackField::Album,
            Self::AlbumArtist => TrackField::AlbumArtist,
            Self::Label => TrackField::Label,
            Self::Genre => TrackField::Genre,
            Self::Composer => TrackField::Composer,
            Self::Grouping => TrackField::Grouping,
            Self::Comment => TrackField::Comment,
            Self::Mix => TrackField::Mix,
            Self::Producer => TrackField::Producer,
            Self::Lyricist => TrackField::Lyricist,
            Self::Publisher => TrackField::Publisher,
            Self::Comment2 => TrackField::Comment2,
            Self::Extra1 => TrackField::Extra1,
            Self::Extra2 => TrackField::Extra2,
            Self::Danceability => TrackField::Danceability,
            Self::Popularity => TrackField::Popularity,
            Self::Happiness => TrackField::Happiness,
            Self::Year => TrackField::Year,
            Self::TrackNo => TrackField::TrackNo,
            Self::DiscNo => TrackField::DiscNo,
            Self::Bpm => TrackField::Bpm,
            Self::Key => TrackField::KeyCamelot,
            Self::Rating => TrackField::Rating,
            Self::Energy => TrackField::Energy,
            Self::Color => TrackField::Color,
        }
    }

    /// The column to read for this field's current value.
    pub fn column(self) -> &'static str {
        self.track_field().column()
    }
}

/// Text from the UI → the values to store. `None`/blank clears the field. Errors are
/// `DbError::Invalid` with a short reason (the UI shows its own localized message).
pub fn parse_value(field: EditField, value: Option<&str>) -> Result<Vec<(TrackField, Json)>> {
    let text = value
        .map(|v| {
            v.chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect::<String>()
        })
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let Some(text) = text else {
        return Ok(if field == EditField::Key {
            vec![
                (TrackField::KeyCamelot, Json::Null),
                (TrackField::KeyOpen, Json::Null),
                (TrackField::KeyMusical, Json::Null),
            ]
        } else {
            vec![(field.track_field(), Json::Null)]
        });
    };
    let int = |lo: i64, hi: i64, what: &'static str| -> Result<Json> {
        text.parse::<i64>()
            .ok()
            .filter(|n| (lo..=hi).contains(n))
            .map(Json::from)
            .ok_or(DbError::Invalid(what))
    };
    let value = match field {
        f if f.is_text() => {
            let max = if matches!(f, EditField::Comment | EditField::Comment2) {
                MAX_COMMENT
            } else {
                MAX_TEXT
            };
            Json::String(text.chars().take(max).collect())
        }
        EditField::Year => int(1000, 2999, "year must be 1000–2999")?,
        EditField::TrackNo | EditField::DiscNo => int(1, 9999, "number must be 1–9999")?,
        EditField::Rating => int(0, 5, "rating must be 0–5")?,
        EditField::Energy => int(1, 10, "energy must be 1–10")?,
        EditField::Danceability | EditField::Popularity | EditField::Happiness => {
            int(1, 10, "score must be 1–10")?
        }
        EditField::Color => cf_core::color::TrackColor::from_name(&text)
            .map(|c| Json::from(c.rgb()))
            .ok_or(DbError::Invalid("unknown color"))?,
        EditField::Bpm => {
            let bpm: f64 = text
                .replace(',', ".")
                .parse()
                .ok()
                .filter(|b: &f64| b.is_finite() && (20.0..=400.0).contains(b))
                .ok_or(DbError::Invalid("BPM must be 20–400"))?;
            Json::from((bpm * 100.0).round() / 100.0)
        }
        EditField::Key => {
            let key = cf_core::key::parse_key(&text).ok_or(DbError::Invalid("unknown key"))?;
            return Ok(vec![
                (TrackField::KeyCamelot, Json::from(key.camelot)),
                (TrackField::KeyOpen, Json::from(key.open)),
                (TrackField::KeyMusical, Json::from(key.musical)),
            ]);
        }
        _ => return Err(DbError::Invalid("field can't be edited")),
    };
    Ok(vec![(field.track_field(), value)])
}

impl Db {
    /// Sets `field` to `value` on every track, as one undoable action. Returns how many values
    /// actually changed (0 = nothing to do, and no history entry is left behind).
    pub fn edit_tracks(
        &self,
        track_ids: &[i64],
        field: EditField,
        value: Option<&str>,
        now_ms: i64,
    ) -> Result<usize> {
        if track_ids.len() > MAX_EDIT_TRACKS {
            return Err(DbError::Invalid("too many tracks"));
        }
        let values = parse_value(field, value)?;
        self.write(|tx| {
            // A direct edit: the user typed this value, so locked fields are written too.
            let batch = Batch::begin_as(
                tx,
                EDIT_LABEL,
                now_ms,
                FieldSource::User,
                LockPolicy::Override,
            )?;
            for &id in track_ids {
                for (f, v) in &values {
                    batch.set_track_field(tx, id, *f, v, now_ms)?;
                }
            }
            let changes: i64 = tx.query_row(
                "SELECT count(*) FROM edit_log WHERE batch_id = ?1",
                [batch.id()],
                |r| r.get(0),
            )?;
            if changes == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(usize::try_from(changes).unwrap_or(0))
        })
    }
}

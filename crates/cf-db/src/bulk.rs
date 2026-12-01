//! Bulk edit and find & replace (TAG-01/02): one or more per-field operations over a set of
//! tracks, previewed first, then applied as one undoable action.
//!
//! Regexes use the `regex` crate (linear-time matching, no catastrophic backtracking) with a
//! compiled-size cap, so a hostile or accidental pattern can't hang the app.

use std::collections::HashMap;

use regex::{Regex, RegexBuilder};
use rusqlite::{Connection, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;

use crate::{
    Db, DbError, Result,
    edit::{EDIT_LABEL, EditField, MAX_EDIT_TRACKS, parse_value},
    history::Batch,
};

/// Longest find pattern accepted.
const MAX_PATTERN: usize = 500;
/// Compiled regex size cap (bytes).
const REGEX_SIZE: usize = 1 << 20;
/// Example changes returned by a preview.
const PREVIEW_ROWS: usize = 200;

/// What to do to one field.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "mode")]
pub enum BulkOp {
    Set {
        value: String,
    },
    Clear,
    Prepend {
        value: String,
    },
    Append {
        value: String,
    },
    /// Find & replace. Without `regex` the find text is literal; with it, `$1`… work in `with`.
    #[serde(rename_all = "camelCase")]
    Replace {
        find: String,
        with: String,
        regex: bool,
        match_case: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BulkEdit {
    pub field: EditField,
    pub op: BulkOp,
}

/// One value that would change.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BulkChange {
    pub track_id: f64,
    pub title: Option<String>,
    pub field: EditField,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BulkPreview {
    /// Values that would change, in total.
    pub changes: u32,
    /// Tracks with at least one change.
    pub tracks: u32,
    /// The first changes, for review.
    pub sample: Vec<BulkChange>,
}

/// A field's value across the selection, for the bulk dialog ("Mixed" when they differ).
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldSummary {
    pub field: EditField,
    /// The shared value, when every selected track has the same one.
    pub value: Option<String>,
    pub mixed: bool,
}

/// Every field the bulk dialog offers, in order.
pub const BULK_FIELDS: &[EditField] = &[
    EditField::Title,
    EditField::Artist,
    EditField::Remixer,
    EditField::Album,
    EditField::AlbumArtist,
    EditField::Label,
    EditField::Genre,
    EditField::Composer,
    EditField::Grouping,
    EditField::Comment,
    EditField::Year,
    EditField::Bpm,
    EditField::Key,
    EditField::Rating,
];

/// A compiled operation.
enum Compiled {
    /// Same stored value(s) for every track: Set / Clear.
    Fixed(Vec<(crate::history::TrackField, Json)>),
    Prepend(String),
    Append(String),
    Replace(Regex, String),
}

fn compile(edit: &BulkEdit) -> Result<Compiled> {
    let text_only = || {
        if edit.field.is_text() {
            Ok(())
        } else {
            Err(DbError::Invalid("only text fields support this"))
        }
    };
    Ok(match &edit.op {
        BulkOp::Set { value } => Compiled::Fixed(parse_value(edit.field, Some(value))?),
        BulkOp::Clear => Compiled::Fixed(parse_value(edit.field, None)?),
        BulkOp::Prepend { value } => {
            text_only()?;
            Compiled::Prepend(value.clone())
        }
        BulkOp::Append { value } => {
            text_only()?;
            Compiled::Append(value.clone())
        }
        BulkOp::Replace {
            find,
            with,
            regex,
            match_case,
        } => {
            text_only()?;
            if find.is_empty() || find.len() > MAX_PATTERN || with.len() > MAX_PATTERN {
                return Err(DbError::Invalid("find text is empty or too long"));
            }
            let pattern = if *regex {
                find.clone()
            } else {
                regex::escape(find)
            };
            let re = RegexBuilder::new(&pattern)
                .case_insensitive(!match_case)
                .size_limit(REGEX_SIZE)
                .build()
                .map_err(|_| DbError::Invalid("invalid regular expression"))?;
            // Literal mode: `$` in the replacement is plain text.
            let with = if *regex {
                with.clone()
            } else {
                with.replace('$', "$$")
            };
            Compiled::Replace(re, with)
        }
    })
}

/// New text for one current value, or `None` if it doesn't change.
fn apply_text(op: &Compiled, current: Option<&str>) -> Option<String> {
    let cur = current.unwrap_or("");
    let next = match op {
        Compiled::Prepend(v) => format!("{v}{cur}"),
        Compiled::Append(v) => format!("{cur}{v}"),
        Compiled::Replace(re, with) => {
            if !re.is_match(cur) {
                return None;
            }
            re.replace_all(cur, with.as_str()).into_owned()
        }
        Compiled::Fixed(_) => return None,
    };
    (next != cur).then_some(next)
}

/// `(track id, title, current value)`.
type CurrentValue = (i64, Option<String>, Option<String>);

/// `(track id, title, current value)` for the given tracks and field.
fn current_values(
    conn: &Connection,
    ids_json: &str,
    field: EditField,
) -> Result<Vec<CurrentValue>> {
    // Column from the closed EditField set; ids bound as one JSON array.
    let sql = format!(
        "SELECT t.id, t.title, CAST({} AS TEXT) FROM track t
         WHERE t.id IN (SELECT value FROM json_each(?1)) ORDER BY t.id",
        field.column()
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([ids_json], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    rows.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(Into::into)
}

fn ids_json(ids: &[i64]) -> Result<String> {
    if ids.is_empty() || ids.len() > MAX_EDIT_TRACKS {
        return Err(DbError::Invalid("track count out of range"));
    }
    Ok(serde_json::to_string(ids)?)
}

/// For text ops: `(track, title, field, old, new)` of every value that changes.
type Planned = Vec<(i64, Option<String>, EditField, Option<String>, Json)>;

fn plan(conn: &Connection, ids: &str, edits: &[(EditField, Compiled)]) -> Result<Planned> {
    let mut out = Vec::new();
    for (field, op) in edits {
        let rows = current_values(conn, ids, *field)?;
        for (id, title, cur) in rows {
            match op {
                Compiled::Fixed(values) => {
                    // Preview shows the first stored value (Key: Camelot); apply writes all of them.
                    let new = values.first().map_or(Json::Null, |(_, v)| v.clone());
                    let new_text = json_text(&new);
                    if new_text != cur {
                        out.push((id, title, *field, cur, new));
                    }
                }
                _ => {
                    if let Some(next) = apply_text(op, cur.as_deref()) {
                        let next: String = next.chars().take(2048).collect();
                        let value = if next.trim().is_empty() {
                            Json::Null
                        } else {
                            Json::String(next)
                        };
                        out.push((id, title, *field, cur, value));
                    }
                }
            }
        }
    }
    Ok(out)
}

fn json_text(v: &Json) -> Option<String> {
    match v {
        Json::Null => None,
        Json::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn compile_all(edits: &[BulkEdit]) -> Result<Vec<(EditField, Compiled)>> {
    if edits.is_empty() || edits.len() > BULK_FIELDS.len() {
        return Err(DbError::Invalid("no fields to change"));
    }
    edits.iter().map(|e| Ok((e.field, compile(e)?))).collect()
}

/// Checks the edits (field/mode combinations, regex syntax, values) without touching the database.
pub fn validate(edits: &[BulkEdit]) -> Result<()> {
    compile_all(edits).map(|_| ())
}

impl Db {
    /// What `bulk_apply` would change, without changing anything.
    pub fn bulk_preview(&self, ids: &[i64], edits: &[BulkEdit]) -> Result<BulkPreview> {
        let ids = ids_json(ids)?;
        let compiled = compile_all(edits)?;
        self.read(|conn| {
            let planned = plan(conn, &ids, &compiled)?;
            let mut tracks: Vec<i64> = planned.iter().map(|p| p.0).collect();
            tracks.sort_unstable();
            tracks.dedup();
            #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
            let sample = planned
                .iter()
                .take(PREVIEW_ROWS)
                .map(|(id, title, field, old, new)| BulkChange {
                    track_id: *id as f64,
                    title: title.clone(),
                    field: *field,
                    old: old.clone(),
                    new: json_text(new),
                })
                .collect();
            Ok(BulkPreview {
                changes: u32::try_from(planned.len()).unwrap_or(u32::MAX),
                tracks: u32::try_from(tracks.len()).unwrap_or(u32::MAX),
                sample,
            })
        })
    }

    /// Applies the edits as one undoable action. Returns how many values changed.
    pub fn bulk_apply(&self, ids: &[i64], edits: &[BulkEdit], now_ms: i64) -> Result<usize> {
        let ids = ids_json(ids)?;
        let compiled = compile_all(edits)?;
        self.write(|tx| {
            let planned = plan(tx, &ids, &compiled)?;
            if planned.is_empty() {
                return Ok(0);
            }
            let fixed: HashMap<EditField, &Vec<(crate::history::TrackField, Json)>> = compiled
                .iter()
                .filter_map(|(f, c)| match c {
                    Compiled::Fixed(v) => Some((*f, v)),
                    _ => None,
                })
                .collect();
            let batch = Batch::begin(tx, EDIT_LABEL, now_ms)?;
            for (id, _, field, _, new) in &planned {
                match fixed.get(field) {
                    Some(values) => {
                        for (tf, v) in *values {
                            batch.set_track_field(tx, *id, *tf, v, now_ms)?;
                        }
                    }
                    None => batch.set_track_field(tx, *id, field.track_field(), new, now_ms)?,
                }
            }
            Ok(planned.len())
        })
    }

    /// Per-field shared value or "mixed" across the given tracks.
    pub fn field_summary(&self, ids: &[i64]) -> Result<Vec<FieldSummary>> {
        let ids = ids_json(ids)?;
        self.read(|conn| {
            BULK_FIELDS
                .iter()
                .map(|&field| {
                    let sql = format!(
                        "SELECT count(DISTINCT coalesce(CAST({col} AS TEXT), '')), \
                         min(CAST({col} AS TEXT)) FROM track WHERE id IN (SELECT value FROM json_each(?1))",
                        col = field.column()
                    );
                    let (distinct, value): (i64, Option<String>) = conn
                        .prepare_cached(&sql)?
                        .query_row([&ids], |r| Ok((r.get(0)?, r.get(1)?)))?;
                    Ok(FieldSummary {
                        field,
                        mixed: distinct > 1,
                        value: if distinct == 1 { value } else { None },
                    })
                })
                .collect()
        })
    }

    /// Track ids at the given positions of a query (the grid selects by position).
    pub fn track_ids_at(
        &self,
        q: &crate::library::TrackQuery,
        ranges: &[(u32, u32)],
    ) -> Result<Vec<i64>> {
        let filter = q
            .search
            .as_deref()
            .map(crate::query::parse)
            .unwrap_or_default();
        let order = crate::library::order_by(&q.sort);
        let sql = format!(
            "SELECT t.id FROM track t {} ORDER BY {order} LIMIT ? OFFSET ?",
            filter.where_clause()
        );
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(&sql)?;
            let mut out = Vec::new();
            for &(start, end) in ranges {
                if end <= start {
                    continue;
                }
                let mut params: Vec<SqlValue> = filter.params.clone();
                params.push(SqlValue::Integer(i64::from(end - start)));
                params.push(SqlValue::Integer(i64::from(start)));
                let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| r.get(0))?;
                for id in rows {
                    out.push(id?);
                    if out.len() > MAX_EDIT_TRACKS {
                        return Err(DbError::Invalid("too many tracks"));
                    }
                }
            }
            Ok(out)
        })
    }
}

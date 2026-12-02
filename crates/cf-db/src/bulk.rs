//! Bulk edit and find & replace (TAG-01/02): one or more per-field operations over a set of
//! tracks, previewed first, then applied as one undoable action.
//!
//! Regexes use the `regex` crate (linear-time matching, no catastrophic backtracking) with a
//! compiled-size cap, and replacement output is capped while it's built (a pattern that matches
//! the empty string inserts at every position), so a hostile or accidental pattern can't hang the
//! app or blow up memory. Every new value goes through the same `parse_value` as a single edit.

use std::collections::{HashMap, HashSet};

use regex::{Regex, RegexBuilder};
use rusqlite::{Connection, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;

use crate::{
    Db, DbError, Result,
    edit::{EDIT_LABEL, EditField, MAX_EDIT_TRACKS, parse_value},
    history::{Batch, Written},
};

/// Longest find pattern accepted.
const MAX_PATTERN: usize = 500;
/// Compiled regex size cap (bytes).
const REGEX_SIZE: usize = 1 << 20;
/// Example changes returned by a preview.
const PREVIEW_ROWS: usize = 200;
/// Text built by prepend/append/replace stops growing here (bytes); `parse_value` then trims
/// it to the field's limit (at most 2048 chars = 8 KiB of UTF-8).
const MAX_BUILT: usize = 8 * 1024;
/// How often (in changed values) a bulk apply checks for cancellation.
const CANCEL_EVERY: usize = 1024;
/// Most disjoint position ranges a grid selection may resolve at once (each one is a query).
const MAX_RANGES: usize = 1_000;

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
    /// Values left out because their field is locked on that track (SAFE-08).
    pub locked_skipped: u32,
}

/// Result of [`Db::bulk_apply`].
#[derive(Debug, Clone, Copy, Default, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BulkApplied {
    /// Values written.
    pub changes: u32,
    /// Values skipped because their field is locked.
    pub locked_skipped: u32,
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
    EditField::Mix,
    EditField::Producer,
    EditField::Lyricist,
    EditField::Publisher,
    EditField::Comment2,
    EditField::Extra1,
    EditField::Extra2,
    EditField::Year,
    EditField::Bpm,
    EditField::Key,
    EditField::Rating,
    EditField::Energy,
    EditField::Danceability,
    EditField::Popularity,
    EditField::Happiness,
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
        BulkOp::Prepend { value } | BulkOp::Append { value } => {
            text_only()?;
            if value.is_empty() || value.len() > MAX_PATTERN {
                return Err(DbError::Invalid("text to add is empty or too long"));
            }
            if matches!(edit.op, BulkOp::Prepend { .. }) {
                Compiled::Prepend(value.clone())
            } else {
                Compiled::Append(value.clone())
            }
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
        Compiled::Replace(re, with) => replace_capped(re, with, cur)?,
        Compiled::Fixed(_) => return None,
    };
    (next != cur).then_some(next)
}

/// `re.replace_all(cur, with)`, but stops once the output passes [`MAX_BUILT`]. `None` if
/// nothing matches.
fn replace_capped(re: &Regex, with: &str, cur: &str) -> Option<String> {
    let mut out = String::new();
    let mut last = 0;
    let mut matched = false;
    for caps in re.captures_iter(cur) {
        let Some(m) = caps.get(0) else { continue };
        matched = true;
        out.push_str(cur.get(last..m.start()).unwrap_or_default());
        caps.expand(with, &mut out);
        last = m.end();
        if out.len() > MAX_BUILT {
            return Some(out);
        }
    }
    if !matched {
        return None;
    }
    out.push_str(cur.get(last..).unwrap_or_default());
    Some(out)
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

/// One value that changes: `(track, title, field, old, new)`.
type Planned = (i64, Option<String>, EditField, Option<String>, Json);

/// `(track, lock column)` pairs that are locked, among the given tracks.
fn locked_pairs(conn: &Connection, ids_json: &str) -> Result<HashSet<(i64, &'static str)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT track_id, field FROM field_meta
         WHERE locked = 1 AND track_id IN (SELECT value FROM json_each(?1))",
    )?;
    let rows = stmt.query_map([ids_json], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out = HashSet::new();
    for row in rows {
        let (id, field) = row?;
        if let Some(f) = crate::history::TrackField::from_column(&field) {
            out.insert((id, f.column()));
        }
    }
    Ok(out)
}

/// Calls `each` for every value that would change, with whether its field is locked on that
/// track. Streams: nothing is collected, so a preview of 200k tracks keeps only what the caller
/// keeps.
fn plan_each(
    conn: &Connection,
    ids: &str,
    edits: &[(EditField, Compiled)],
    mut each: impl FnMut(Planned, bool) -> Result<()>,
) -> Result<()> {
    let locks = locked_pairs(conn, ids)?;
    for (field, op) in edits {
        let lock_col = field.track_field().lock_key().column();
        let rows = current_values(conn, ids, *field)?;
        for (id, title, cur) in rows {
            match op {
                Compiled::Fixed(values) => {
                    // Preview shows the first stored value (Key: Camelot); apply writes all of them.
                    let new = values.first().map_or(Json::Null, |(_, v)| v.clone());
                    let new_text = json_text(&new);
                    if new_text != cur {
                        each(
                            (id, title, *field, cur, new),
                            locks.contains(&(id, lock_col)),
                        )?;
                    }
                }
                _ => {
                    if let Some(next) = apply_text(op, cur.as_deref()) {
                        // Same cleaning and length limit as a single edit (text fields: one value).
                        let value = parse_value(*field, Some(&next))?
                            .into_iter()
                            .next()
                            .map_or(Json::Null, |(_, v)| v);
                        if json_text(&value) != cur {
                            each(
                                (id, title, *field, cur, value),
                                locks.contains(&(id, lock_col)),
                            )?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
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
    // One operation per field: apply looks Set/Clear values up by field.
    for (i, e) in edits.iter().enumerate() {
        if edits[..i].iter().any(|o| o.field == e.field) {
            return Err(DbError::Invalid("a field appears twice"));
        }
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
            let mut changes: usize = 0;
            let mut locked_skipped: usize = 0;
            let mut tracks = HashSet::new();
            let mut sample = Vec::new();
            plan_each(
                conn,
                &ids,
                &compiled,
                |(id, title, field, old, new), locked| {
                    if locked {
                        locked_skipped += 1;
                        return Ok(());
                    }
                    changes += 1;
                    tracks.insert(id);
                    if sample.len() < PREVIEW_ROWS {
                        #[allow(clippy::cast_precision_loss)] // ids stay far below 2^53
                        sample.push(BulkChange {
                            track_id: id as f64,
                            title,
                            field,
                            old,
                            new: json_text(&new),
                        });
                    }
                    Ok(())
                },
            )?;
            Ok(BulkPreview {
                changes: u32::try_from(changes).unwrap_or(u32::MAX),
                tracks: u32::try_from(tracks.len()).unwrap_or(u32::MAX),
                sample,
                locked_skipped: u32::try_from(locked_skipped).unwrap_or(u32::MAX),
            })
        })
    }

    /// Applies the edits as one undoable action (locked fields are skipped and counted).
    ///
    /// `cancelled` is polled every [`CANCEL_EVERY`] values; when it returns true the whole action
    /// is rolled back and [`DbError::Cancelled`] returned.
    pub fn bulk_apply(
        &self,
        ids: &[i64],
        edits: &[BulkEdit],
        now_ms: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<BulkApplied> {
        let ids = ids_json(ids)?;
        let compiled = compile_all(edits)?;
        self.write(|tx| {
            // Count first: a batch is only started when something changes (starting one discards
            // the redo stack). Two passes in one transaction see the same rows.
            let mut total = 0usize;
            let mut skipped = 0usize;
            plan_each(tx, &ids, &compiled, |_, locked| {
                if locked {
                    skipped += 1;
                    return Ok(());
                }
                total += 1;
                if total.is_multiple_of(CANCEL_EVERY) && cancelled() {
                    return Err(DbError::Cancelled);
                }
                Ok(())
            })?;
            let skipped = u32::try_from(skipped).unwrap_or(u32::MAX);
            if total == 0 {
                return Ok(BulkApplied {
                    changes: 0,
                    locked_skipped: skipped,
                });
            }
            if cancelled() {
                return Err(DbError::Cancelled);
            }
            let fixed: HashMap<EditField, &Vec<(crate::history::TrackField, Json)>> = compiled
                .iter()
                .filter_map(|(f, c)| match c {
                    Compiled::Fixed(v) => Some((*f, v)),
                    _ => None,
                })
                .collect();
            let batch = Batch::begin(tx, EDIT_LABEL, now_ms)?;
            let mut done = 0usize;
            plan_each(tx, &ids, &compiled, |(id, _, field, _, new), locked| {
                if locked {
                    return Ok(());
                }
                done += 1;
                if done.is_multiple_of(CANCEL_EVERY) && cancelled() {
                    return Err(DbError::Cancelled);
                }
                match fixed.get(&field) {
                    Some(values) => {
                        for (tf, v) in *values {
                            batch.set_track_field(tx, id, *tf, v, now_ms)?;
                        }
                    }
                    None => {
                        if batch.set_track_field(tx, id, field.track_field(), &new, now_ms)?
                            == Written::Locked
                        {
                            done -= 1;
                        }
                    }
                }
                Ok(())
            })?;
            Ok(BulkApplied {
                changes: u32::try_from(done).unwrap_or(u32::MAX),
                locked_skipped: skipped,
            })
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
        self.ids_at(q, ranges, "t.id")
    }

    /// Playlist positions (entries) at the given grid positions of a playlist query.
    pub fn entries_at(
        &self,
        q: &crate::library::TrackQuery,
        ranges: &[(u32, u32)],
    ) -> Result<Vec<i64>> {
        self.ids_at(q, ranges, "pt.position")
    }

    /// `what` (a fixed column expression) of the rows at grid positions.
    fn ids_at(
        &self,
        q: &crate::library::TrackQuery,
        ranges: &[(u32, u32)],
        what: &'static str,
    ) -> Result<Vec<i64>> {
        let ranges = merge_ranges(ranges);
        if ranges.len() > MAX_RANGES {
            return Err(DbError::Invalid("selection has too many separate ranges"));
        }
        self.read(|conn| {
            let scope = crate::library::scope(conn, q)?;
            if what == "pt.position" && !scope.playlist {
                return Err(DbError::Invalid("not a playlist"));
            }
            let filter = &scope.filter;
            let sql = format!(
                "SELECT {what} FROM {} {} ORDER BY {} LIMIT ? OFFSET ?",
                scope.from,
                filter.where_clause(),
                scope.order(&q.sort)
            );
            let mut stmt = conn.prepare_cached(&sql)?;
            let mut out = Vec::new();
            for (start, end) in ranges {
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

/// Sorted, non-empty, with overlapping or touching ranges joined.
fn merge_ranges(ranges: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut sorted: Vec<(u32, u32)> = ranges.iter().copied().filter(|(s, e)| e > s).collect();
    sorted.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::with_capacity(sorted.len());
    for (start, end) in sorted {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn replace_output_is_capped() {
        let re = Regex::new("").unwrap(); // matches at every position
        let big = "x".repeat(500);
        let out = replace_capped(&re, &big, &"a".repeat(2048)).unwrap();
        assert!(out.len() <= MAX_BUILT + big.len());
        assert_eq!(replace_capped(&Regex::new("z").unwrap(), "y", "abc"), None);
        let re = Regex::new("(o)").unwrap();
        assert_eq!(replace_capped(&re, "[$1]", "foo").unwrap(), "f[o][o]");
    }

    #[test]
    fn ranges_merge() {
        assert_eq!(
            merge_ranges(&[(5, 8), (0, 2), (2, 3), (7, 10), (4, 4)]),
            vec![(0, 3), (5, 10)]
        );
    }
}

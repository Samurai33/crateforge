//! Search query syntax (LIB-03/13): `artist:daft bpm:120-128 key:8A,9A rating>=4 -genre:house
//! is:missing no:art "exact phrase" deep house`.
//!
//! The parser is lenient: anything it doesn't recognize is free text, so typing never produces an
//! error. SQL comes only from the closed [`Field`] / [`Flag`] sets below; every user value is a
//! bound parameter (SECURITY.md §4). Free text goes to FTS5 as quoted terms, which neutralizes
//! FTS operators.

use rusqlite::types::Value as SqlValue;

/// Text and number fields the syntax understands, with the names users type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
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
    Format,
    Path,
    Year,
    Bpm,
    Rating,
    Energy,
    Bitrate,
    /// Seconds (or `m:ss`) in queries, milliseconds in the table.
    Duration,
    /// Matches Camelot, Open Key or musical notation (normalized to Camelot).
    Key,
    /// A palette color name (`cf_core::color`).
    Color,
}

/// Names users can type before `:`, with aliases. Also the autocomplete list.
pub const FIELD_NAMES: &[(&str, Field)] = &[
    ("title", Field::Title),
    ("artist", Field::Artist),
    ("remixer", Field::Remixer),
    ("album", Field::Album),
    ("albumartist", Field::AlbumArtist),
    ("label", Field::Label),
    ("genre", Field::Genre),
    ("composer", Field::Composer),
    ("grouping", Field::Grouping),
    ("comment", Field::Comment),
    ("format", Field::Format),
    ("path", Field::Path),
    ("year", Field::Year),
    ("bpm", Field::Bpm),
    ("rating", Field::Rating),
    ("energy", Field::Energy),
    ("bitrate", Field::Bitrate),
    ("duration", Field::Duration),
    ("time", Field::Duration),
    ("key", Field::Key),
    ("color", Field::Color),
];

impl Field {
    /// SQL column (closed set, safe to interpolate).
    pub fn column(self) -> &'static str {
        match self {
            Self::Title => "t.title",
            Self::Artist => "t.artist",
            Self::Remixer => "t.remixer",
            Self::Album => "t.album",
            Self::AlbumArtist => "t.album_artist",
            Self::Label => "t.label",
            Self::Genre => "t.genre",
            Self::Composer => "t.composer",
            Self::Grouping => "t.grouping",
            Self::Comment => "t.comment",
            Self::Format => "t.format",
            Self::Path => "t.path",
            Self::Year => "t.year",
            Self::Bpm => "t.bpm",
            Self::Rating => "t.rating",
            Self::Energy => "t.energy",
            Self::Bitrate => "t.bitrate",
            Self::Duration => "t.duration_ms",
            Self::Key => "t.key_camelot",
            Self::Color => "t.color",
        }
    }

    pub fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::Year | Self::Bpm | Self::Rating | Self::Energy | Self::Bitrate | Self::Duration
        )
    }

    fn by_name(name: &str) -> Option<Self> {
        FIELD_NAMES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|&(_, f)| f)
    }
}

/// `is:` / `has:` / `no:` values.
pub const FLAG_NAMES: &[&str] = &[
    "missing", "incoming", "art", "cues", "color", "analyzed", "archived",
];

/// Condition that hides archived tracks (LIB-16); added unless the search asks for them.
pub(crate) const LIVE_SQL: &str = "t.date_archived IS NULL";

/// The WHERE part of a track query.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Filter {
    /// `AND`-joined conditions over `track t`, with `?` placeholders.
    pub conditions: Vec<String>,
    /// Values for the placeholders, in order.
    pub params: Vec<SqlValue>,
}

impl Filter {
    /// `WHERE …` or empty.
    pub fn where_clause(&self) -> String {
        if self.conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", self.conditions.join(" AND "))
        }
    }
}

/// Longest query we parse (the command already caps the string; this bounds the work).
const MAX_TERMS: usize = 16;

/// Parses a search string into SQL conditions. Archived tracks are hidden unless the search
/// mentions `is:archived` / `no:archived` (LIB-16).
pub fn parse(input: &str) -> Filter {
    let mut filter = parse_rule(input);
    if !mentions_archived(input) {
        filter.conditions.push(LIVE_SQL.to_owned());
    }
    filter
}

fn mentions_archived(input: &str) -> bool {
    tokenize(input).iter().take(MAX_TERMS).any(|t| {
        let text = t.text.trim_start_matches('-').to_ascii_lowercase();
        !t.quoted
            && ["is:archived", "has:archived", "no:archived"]
                .iter()
                .any(|p| text == *p)
    })
}

/// Like [`parse`] but without the archive default: for a rule inside a smartlist, whose own
/// result is filtered once at the top.
pub(crate) fn parse_rule(input: &str) -> Filter {
    let mut filter = Filter::default();
    let mut free: Vec<String> = Vec::new();
    for token in tokenize(input).into_iter().take(MAX_TERMS) {
        let (negated, body) = match token.text.strip_prefix('-') {
            Some(rest) if !token.quoted && !rest.is_empty() => (true, rest),
            _ => (false, token.text.as_str()),
        };
        let condition = if token.quoted {
            None
        } else {
            structured(body, &mut filter.params)
        };
        match condition {
            Some(sql) if negated => filter.conditions.push(format!("NOT ({sql})")),
            Some(sql) => filter.conditions.push(sql),
            None => {
                if let Some(term) = fts_term(body, token.quoted) {
                    if negated {
                        filter.conditions.push(
                            "t.id NOT IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?)"
                                .into(),
                        );
                        filter.params.push(SqlValue::Text(term));
                    } else {
                        free.push(term);
                    }
                }
            }
        }
    }
    if !free.is_empty() {
        filter
            .conditions
            .push("t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?)".into());
        filter.params.push(SqlValue::Text(free.join(" ")));
    }
    filter
}

#[derive(Debug)]
struct Token {
    text: String,
    quoted: bool,
}

/// Splits on whitespace; `"…"` keeps spaces (also as a value: `artist:"daft punk"`).
fn tokenize(input: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut whole_quoted = false;
    for c in input.chars() {
        match c {
            '"' => {
                if !in_quotes && cur.is_empty() {
                    whole_quoted = true;
                }
                in_quotes = !in_quotes;
            }
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(Token {
                        text: std::mem::take(&mut cur),
                        quoted: whole_quoted,
                    });
                }
                whole_quoted = false;
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(Token {
            text: cur,
            quoted: whole_quoted,
        });
    }
    out
}

/// `field:value`, `field>=n`, `is:x`, `has:x`, `no:x`, `tag:x` → SQL, or `None` (free text).
fn structured(body: &str, params: &mut Vec<SqlValue>) -> Option<String> {
    for op in [">=", "<=", ">", "<"] {
        if let Some((name, value)) = body.split_once(op) {
            let field = Field::by_name(name).filter(|f| f.is_numeric())?;
            let v = number(field, value)?;
            params.push(v);
            return Some(format!("{} {op} ?", field.column()));
        }
    }
    let (name, value) = body.split_once(':')?;
    if value.is_empty() {
        return None;
    }
    match name.to_ascii_lowercase().as_str() {
        "is" | "has" => flag(value, true),
        "no" => flag(value, false),
        "tag" => {
            params.push(SqlValue::Text(value.to_owned()));
            Some(
                "t.id IN (SELECT tt.track_id FROM track_tag tt JOIN tag g ON g.id = tt.tag_id \
                 WHERE g.name = ? COLLATE NOCASE)"
                    .into(),
            )
        }
        _ => {
            let field = Field::by_name(name)?;
            field_value(field, value, params)
        }
    }
}

fn flag(value: &str, present: bool) -> Option<String> {
    let sql = match value.to_ascii_lowercase().as_str() {
        "missing" => "t.missing = 1",
        "incoming" => "t.incoming = 1",
        "art" => "coalesce(t.art_sha, '') != ''",
        "cues" => "EXISTS (SELECT 1 FROM cue c WHERE c.track_id = t.id)",
        "color" => "t.color IS NOT NULL",
        "analyzed" => crate::health::ANALYZED_SQL,
        "archived" => "t.date_archived IS NOT NULL",
        _ => return None,
    };
    Some(if present {
        sql.to_owned()
    } else {
        format!("NOT ({sql})")
    })
}

/// `bpm:124`, `bpm:120-128`, `key:8A,9A`, `artist:daft` (contains), `format:mp3` (equals).
fn field_value(field: Field, value: &str, params: &mut Vec<SqlValue>) -> Option<String> {
    let alternatives: Vec<&str> = value
        .split(',')
        .filter(|v| !v.is_empty())
        .take(24)
        .collect();
    if alternatives.is_empty() {
        return None;
    }
    let mut parts = Vec::with_capacity(alternatives.len());
    for alt in alternatives {
        parts.push(single(field, alt, params)?);
    }
    Some(if parts.len() == 1 {
        parts.remove(0)
    } else {
        format!("({})", parts.join(" OR "))
    })
}

fn single(field: Field, value: &str, params: &mut Vec<SqlValue>) -> Option<String> {
    let col = field.column();
    if field == Field::Color {
        let color = cf_core::color::TrackColor::from_name(value)?;
        params.push(SqlValue::Integer(i64::from(color.rgb())));
        return Some(format!("{col} = ?"));
    }
    if field == Field::Key {
        let key = cf_core::key::parse_key(value)?;
        params.push(SqlValue::Text(key.camelot.to_owned()));
        return Some(format!("{col} = ?"));
    }
    if field.is_numeric() {
        // Range `a-b` (a `-` that isn't a leading sign).
        if let Some((a, b)) = value
            .get(1..)
            .and_then(|rest| rest.split_once('-'))
            .map(|(a, b)| (&value[..=a.len()], b))
        {
            let lo = number(field, a)?;
            let hi = number(field, b)?;
            params.push(lo);
            params.push(hi);
            return Some(format!("{col} BETWEEN ? AND ?"));
        }
        let v = number(field, value)?;
        params.push(v);
        // A whole BPM means "this tempo" (124 matches 123.6–124.49); other numbers are exact.
        return Some(if field == Field::Bpm {
            format!("round({col}) = ?")
        } else {
            format!("{col} = ?")
        });
    }
    if field == Field::Format {
        params.push(SqlValue::Text(value.to_owned()));
        return Some(format!("{col} = ? COLLATE NOCASE"));
    }
    // Contains, case-insensitive (ASCII; SQLite LIKE), with LIKE wildcards escaped.
    let escaped: String = value
        .chars()
        .flat_map(|c| match c {
            '%' | '_' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    params.push(SqlValue::Text(format!("%{escaped}%")));
    Some(format!("{col} LIKE ? ESCAPE '\\'"))
}

/// Number in the field's stored unit: durations accept `m:ss` or seconds.
fn number(field: Field, text: &str) -> Option<SqlValue> {
    let text = text.trim();
    if field == Field::Duration {
        let secs = match text.split_once(':') {
            Some((m, s)) => m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?,
            None => text.parse::<f64>().ok()?,
        };
        #[allow(clippy::cast_possible_truncation)] // bounded below
        return (secs.is_finite() && (0.0..1e7).contains(&secs))
            .then_some(SqlValue::Integer((secs * 1000.0) as i64));
    }
    let v: f64 = text.replace(',', ".").parse().ok()?;
    if !v.is_finite() || v.abs() > 1e9 {
        return None;
    }
    Some(if field == Field::Bpm {
        SqlValue::Real(v)
    } else {
        #[allow(clippy::cast_possible_truncation)] // bounded above
        SqlValue::Integer(v.round() as i64)
    })
}

/// Free text → one FTS5 term: `"dee"*` for a word, `"deep house"` for a quoted phrase. Only
/// letters, digits and spaces survive, so FTS operators can't be injected.
fn fts_term(text: &str, phrase: bool) -> Option<String> {
    let clean: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let words: Vec<&str> = clean.split_whitespace().take(8).collect();
    if words.is_empty() {
        return None;
    }
    Some(if phrase {
        format!("\"{}\"", words.join(" "))
    } else {
        words
            .iter()
            .map(|w| format!("\"{w}\"*"))
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// One autocomplete entry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    /// What the list shows (`artist:`, `Daft Punk`, `8A`).
    pub label: String,
    /// The whole search text with the last word completed.
    pub query: String,
    /// `true` for a field name (`artist:`), `false` for a value.
    pub is_field: bool,
}

const MAX_SUGGESTIONS: usize = 8;
const PREFIXES: &[&str] = &["is", "has", "no", "tag"];

impl crate::Db {
    /// Completions for the last word of `input` (LIB-13): field names, `is:`/`no:` flags, tag
    /// names, keys, or the library's most common values of a text field.
    pub fn suggest(&self, input: &str) -> crate::Result<Vec<Suggestion>> {
        let start = last_word_start(input);
        let (head, word) = input.split_at(start);
        let (sign, word) = match word.strip_prefix('-') {
            Some(rest) => ("-", rest),
            None => ("", word),
        };
        let make = |label: String, completion: String, is_field: bool| Suggestion {
            query: format!(
                "{head}{sign}{completion}{}",
                if is_field { "" } else { " " }
            ),
            label,
            is_field,
        };
        let Some((name, partial)) = word.split_once(':') else {
            if word.is_empty() {
                return Ok(Vec::new());
            }
            let names = FIELD_NAMES
                .iter()
                .map(|(n, _)| *n)
                .chain(PREFIXES.iter().copied());
            return Ok(names
                .filter(|n| n.len() > word.len() && n.starts_with(&word.to_ascii_lowercase()))
                .take(MAX_SUGGESTIONS)
                .map(|n| make(format!("{n}:"), format!("{n}:"), true))
                .collect());
        };
        let name_lc = name.to_ascii_lowercase();
        let value = |v: &str| {
            let quoted = if v.contains(char::is_whitespace) {
                format!("\"{v}\"")
            } else {
                v.to_owned()
            };
            make(v.to_owned(), format!("{name}:{quoted}"), false)
        };
        let starts = |v: &str| v.to_lowercase().starts_with(&partial.to_lowercase());
        let values: Vec<String> = match name_lc.as_str() {
            "is" | "has" | "no" => FLAG_NAMES.iter().filter(|f| starts(f)).map(|f| (*f).to_owned()).collect(),
            "tag" => self.read(|c| {
                distinct(c, "SELECT name FROM tag WHERE name LIKE ? ESCAPE '\\' GROUP BY name ORDER BY name LIMIT 8", partial)
            })?,
            _ => match Field::by_name(name) {
                Some(Field::Color) => cf_core::color::TrackColor::ALL
                    .iter()
                    .map(|c| c.name().to_owned())
                    .filter(|n| starts(n))
                    .collect(),
                Some(Field::Key) => (1..=12)
                    .flat_map(|n| [format!("{n}A"), format!("{n}B")])
                    .filter(|k| starts(k))
                    .take(MAX_SUGGESTIONS)
                    .collect(),
                Some(f) if !f.is_numeric() && f != Field::Path => {
                    let col = f.column();
                    let sql = format!(
                        "SELECT {col} FROM track t WHERE {col} LIKE ? ESCAPE '\\' \
                         GROUP BY {col} COLLATE NOCASE ORDER BY count(*) DESC LIMIT 8"
                    );
                    self.read(|c| distinct(c, &sql, partial))?
                }
                _ => Vec::new(),
            },
        };
        Ok(values.iter().map(|v| value(v)).collect())
    }
}

/// Byte index where the last word starts (a quoted value counts as part of its word).
fn last_word_start(input: &str) -> usize {
    let mut in_quotes = false;
    let mut start = 0;
    for (i, c) in input.char_indices() {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c.is_whitespace() && !in_quotes {
            start = i + c.len_utf8();
        }
    }
    start
}

/// Runs a one-column query with a `prefix%` LIKE parameter (wildcards in `prefix` escaped).
fn distinct(conn: &rusqlite::Connection, sql: &str, prefix: &str) -> crate::Result<Vec<String>> {
    let prefix = prefix.trim_matches('"');
    let escaped: String = prefix
        .chars()
        .flat_map(|c| match c {
            '%' | '_' | '\\' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map([format!("{escaped}%")], |r| r.get::<_, Option<String>>(0))?;
    Ok(rows
        .filter_map(|r| r.ok().flatten())
        .filter(|v| !v.is_empty())
        .collect())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn sql(q: &str) -> (String, Vec<SqlValue>) {
        let f = parse(q);
        (f.where_clause(), f.params)
    }

    #[test]
    fn fields_ranges_lists_and_flags() {
        let (w, p) =
            sql("artist:daft bpm:120-128 key:8A,am rating>=4 -genre:house is:missing no:art");
        assert_eq!(
            w,
            "WHERE t.artist LIKE ? ESCAPE '\\' AND t.bpm BETWEEN ? AND ? AND (t.key_camelot = ? OR \
             t.key_camelot = ?) AND t.rating >= ? AND NOT (t.genre LIKE ? ESCAPE '\\') AND \
             t.missing = 1 AND NOT (coalesce(t.art_sha, '') != '') AND t.date_archived IS NULL"
        );
        assert_eq!(
            p,
            vec![
                SqlValue::Text("%daft%".into()),
                SqlValue::Real(120.0),
                SqlValue::Real(128.0),
                SqlValue::Text("8A".into()),
                SqlValue::Text("8A".into()),
                SqlValue::Integer(4),
                SqlValue::Text("%house%".into()),
            ]
        );
    }

    #[test]
    fn free_text_phrases_and_hostile_input() {
        let (w, p) = sql("deep \"tech house\" a%b");
        assert_eq!(
            w,
            "WHERE t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?) AND t.date_archived IS NULL"
        );
        assert_eq!(
            p,
            vec![SqlValue::Text(
                "\"deep\"* \"tech house\" \"a\"* \"b\"*".into()
            )]
        );
        // Unknown field and SQL-looking text stay data.
        let (w, p) = sql("foo:bar artist:x'); DROP TABLE track;-- title:100%_");
        assert!(!w.contains("DROP") && !w.contains("100"));
        assert!(p.contains(&SqlValue::Text("%100\\%\\_%".into())));
        // Durations and invalid numbers.
        assert_eq!(
            sql("time:5:30-7:00").1,
            vec![SqlValue::Integer(330_000), SqlValue::Integer(420_000)]
        );
        assert_eq!(
            sql("bpm>=abc").0,
            "WHERE t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?) AND t.date_archived IS NULL"
        );
        assert_eq!(sql("  ").0, "WHERE t.date_archived IS NULL");
    }
}

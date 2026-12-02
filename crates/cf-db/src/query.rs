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
    Mix,
    Producer,
    Lyricist,
    Publisher,
    Comment2,
    Extra1,
    Extra2,
    Format,
    Path,
    Year,
    Bpm,
    Rating,
    Energy,
    Danceability,
    Popularity,
    Happiness,
    /// Date archived: `YYYY-MM-DD` (that whole day, UTC), `a..b` range, or epoch ms.
    Archived,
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
    ("mix", Field::Mix),
    ("producer", Field::Producer),
    ("lyricist", Field::Lyricist),
    ("publisher", Field::Publisher),
    ("comment2", Field::Comment2),
    ("extra1", Field::Extra1),
    ("extra2", Field::Extra2),
    ("format", Field::Format),
    ("path", Field::Path),
    ("year", Field::Year),
    ("bpm", Field::Bpm),
    ("rating", Field::Rating),
    ("energy", Field::Energy),
    ("danceability", Field::Danceability),
    ("popularity", Field::Popularity),
    ("happiness", Field::Happiness),
    ("archived", Field::Archived),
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
            Self::Mix => "t.mix",
            Self::Producer => "t.producer",
            Self::Lyricist => "t.lyricist",
            Self::Publisher => "t.publisher",
            Self::Comment2 => "t.comment2",
            Self::Extra1 => "t.extra1",
            Self::Extra2 => "t.extra2",
            Self::Danceability => "t.danceability",
            Self::Popularity => "t.popularity",
            Self::Happiness => "t.happiness",
            Self::Archived => "t.date_archived",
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
            Self::Year
                | Self::Bpm
                | Self::Rating
                | Self::Energy
                | Self::Danceability
                | Self::Popularity
                | Self::Happiness
                | Self::Archived
                | Self::Bitrate
                | Self::Duration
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
    "missing", "incoming", "art", "cues", "color", "analyzed", "archived", "locked", "broken",
];

/// `check:` values (the `track_check.status` set, LIB-20).
pub const CHECK_STATUSES: &[&str] = &["ok", "corrupt", "truncated", "unreadable", "timeout"];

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
    // Pushed last, with its parameter last: [`free_text_slot`] relies on it.
    if !free.is_empty() {
        filter.conditions.push(FTS_MATCH_SQL.into());
        filter.params.push(SqlValue::Text(free.join(" ")));
    }
    filter
}

/// The positive free-text condition of a search (all free words, one FTS5 query).
pub(crate) const FTS_MATCH_SQL: &str =
    "t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH ?)";

/// Where [`parse`] put the free-text condition: (index in `conditions`, index of its FTS5 query
/// in `params`). `None` when the search has no free text.
pub(crate) fn free_text_slot(filter: &Filter) -> Option<(usize, usize)> {
    let cond = filter.conditions.iter().position(|c| c == FTS_MATCH_SQL)?;
    let param = filter.params.len().checked_sub(1)?;
    // `parse_rule` pushes it last with its parameter last, and `parse` only adds the
    // parameterless archive condition after it; check rather than trust.
    let before: usize = filter.conditions[..cond]
        .iter()
        .map(|c| c.matches('?').count())
        .sum();
    (before == param && matches!(filter.params[param], SqlValue::Text(_))).then_some((cond, param))
}

/// One parsed term of a search, for the active-filters bar (LIB-18).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct QueryTerm {
    /// The term exactly as typed, quotes and leading `-` included: the UI removes a filter by
    /// deleting this text from the search string.
    pub raw: String,
    /// Byte offsets of `raw` in the query string (UTF-8; JS strings are UTF-16, so prefer `raw`).
    pub start: u32,
    pub end: u32,
    /// Lowercased field / `is` / `has` / `no` / `tag` / `locked` / `check` name for a structured
    /// term, `None` for free text.
    pub field: Option<String>,
    pub negated: bool,
    pub free_text: bool,
}

/// The terms [`parse`] understands in `input` (same tokenizer and limits). Terms that don't
/// filter anything are left out.
pub fn query_explain(input: &str) -> Vec<QueryTerm> {
    let mut out = Vec::new();
    for token in tokenize(input).into_iter().take(MAX_TERMS) {
        let (negated, body) = match token.text.strip_prefix('-') {
            Some(rest) if !token.quoted && !rest.is_empty() => (true, rest),
            _ => (false, token.text.as_str()),
        };
        let structured_hit = if token.quoted {
            None
        } else {
            structured(body, &mut Vec::new()).map(|_| term_name(body))
        };
        let free_text = structured_hit.is_none();
        if free_text && fts_term(body, token.quoted).is_none() {
            continue;
        }
        out.push(QueryTerm {
            raw: input
                .get(token.start..token.end)
                .unwrap_or_default()
                .to_owned(),
            start: u32::try_from(token.start).unwrap_or(u32::MAX),
            end: u32::try_from(token.end).unwrap_or(u32::MAX),
            field: structured_hit,
            negated,
            free_text,
        });
    }
    out
}

/// Name before the operator of a structured term.
fn term_name(body: &str) -> String {
    for op in [">=", "<=", ">", "<"] {
        if let Some((name, _)) = body.split_once(op) {
            return name.to_ascii_lowercase();
        }
    }
    body.split_once(':')
        .map(|(n, _)| n.to_ascii_lowercase())
        .unwrap_or_default()
}

#[derive(Debug)]
struct Token {
    text: String,
    quoted: bool,
    /// Byte range of the token in the input, quotes included.
    start: usize,
    end: usize,
}

/// Splits on whitespace; `"…"` keeps spaces (also as a value: `artist:"daft punk"`).
fn tokenize(input: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut whole_quoted = false;
    let mut start = 0;
    let mut began = false;
    for (i, c) in input.char_indices() {
        if !began && (in_quotes || !c.is_whitespace()) {
            began = true;
            start = i;
        }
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
                        start,
                        end: i,
                    });
                }
                whole_quoted = false;
                began = false;
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(Token {
            text: cur,
            quoted: whole_quoted,
            start,
            end: input.len(),
        });
    }
    out
}

/// `field:value`, `field>=n`, `is:x`, `has:x`, `no:x`, `tag:x` → SQL, or `None` (free text).
/// A term that turns out to be free text leaves `params` untouched (e.g. `key:8A,H#` binds
/// nothing), so placeholders and values never drift apart.
fn structured(body: &str, params: &mut Vec<SqlValue>) -> Option<String> {
    let before = params.len();
    let sql = structured_inner(body, params);
    if sql.is_none() {
        params.truncate(before);
    }
    sql
}

fn structured_inner(body: &str, params: &mut Vec<SqlValue>) -> Option<String> {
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
        "locked" => {
            let columns: Vec<&str> = value
                .split(',')
                .filter_map(|v| Field::by_name(v).map(|f| f.column().trim_start_matches("t.")))
                .take(24)
                .collect();
            if columns.is_empty() {
                return None;
            }
            let mut parts = Vec::with_capacity(columns.len());
            for c in columns {
                params.push(SqlValue::Text(c.to_owned()));
                parts.push(
                    "EXISTS (SELECT 1 FROM field_meta m WHERE m.track_id = t.id AND m.locked = 1 \
                     AND m.field = ?)",
                );
            }
            Some(format!("({})", parts.join(" OR ")))
        }
        "check" => {
            let status = CHECK_STATUSES
                .iter()
                .find(|c| c.eq_ignore_ascii_case(value))?;
            params.push(SqlValue::Text((*status).to_owned()));
            Some("t.id IN (SELECT track_id FROM track_check WHERE status = ?)".into())
        }
        "tag" => {
            // `tag:a,b` = any of the listed tags (a quoted name may hold spaces).
            let names: Vec<&str> = value
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .take(24)
                .collect();
            if names.is_empty() {
                return None;
            }
            for n in &names {
                params.push(SqlValue::Text((*n).to_owned()));
            }
            Some(format!(
                "t.id IN (SELECT tt.track_id FROM track_tag tt JOIN tag g ON g.id = tt.tag_id                  WHERE g.name COLLATE NOCASE IN ({}))",
                vec!["?"; names.len()].join(", ")
            ))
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
        "locked" => "EXISTS (SELECT 1 FROM field_meta m WHERE m.track_id = t.id AND m.locked = 1)",
        "broken" => {
            "EXISTS (SELECT 1 FROM track_check k WHERE k.track_id = t.id AND k.status != 'ok')"
        }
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
    if field == Field::Archived {
        if let Some((a, b)) = value.split_once("..") {
            params.push(SqlValue::Integer(date_or_ms(a)?));
            params.push(SqlValue::Integer(date_or_ms(b)? + day_len(b)));
            return Some(format!("{col} BETWEEN ? AND ?"));
        }
        let lo = date_or_ms(value)?;
        params.push(SqlValue::Integer(lo));
        params.push(SqlValue::Integer(lo + day_len(value)));
        return Some(format!("{col} BETWEEN ? AND ?"));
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

const DAY_MS: i64 = 86_400_000;

/// `YYYY-MM-DD` → epoch ms of that day's start (UTC), or a plain integer (epoch ms).
fn date_or_ms(text: &str) -> Option<i64> {
    let text = text.trim();
    if !text.contains('-') {
        return text.parse::<i64>().ok().filter(|v| v.abs() < i64::MAX / 4);
    }
    let mut it = text.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if it.next().is_some()
        || !(1970..=2999).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=31).contains(&d)
    {
        return None;
    }
    // Days since the epoch (proleptic Gregorian, Hinnant's algorithm).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * DAY_MS)
}

/// How far a `date_or_ms` value extends: a day for a date, nothing for epoch ms.
fn day_len(text: &str) -> i64 {
    if text.contains('-') { DAY_MS - 1 } else { 0 }
}

/// Number in the field's stored unit: durations accept `m:ss` or seconds.
fn number(field: Field, text: &str) -> Option<SqlValue> {
    let text = text.trim();
    if field == Field::Archived {
        return date_or_ms(text).map(SqlValue::Integer);
    }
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
const PREFIXES: &[&str] = &["is", "has", "no", "tag", "locked", "check"];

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
            "check" => CHECK_STATUSES
                .iter()
                .filter(|c| starts(c))
                .map(|c| (*c).to_owned())
                .collect(),
            "locked" => FIELD_NAMES
                .iter()
                .map(|(n, _)| *n)
                .filter(|n| starts(n))
                .take(MAX_SUGGESTIONS)
                .map(str::to_owned)
                .collect(),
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

    #[test]
    fn tag_lists_are_any_of() {
        let (w, p) = sql("tag:\"deep house\",vocal -tag:a,b tag:x");
        assert!(w.contains("IN (?, ?))") && w.contains("NOT (t.id IN"));
        assert_eq!(p[0], SqlValue::Text("deep house".into()));
        assert_eq!(p.len(), 5);
    }
}

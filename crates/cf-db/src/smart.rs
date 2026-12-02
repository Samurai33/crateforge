//! Smartlist rules (PL-02/06) compiled to SQL.
//!
//! Fields and operators are closed enums: only `&'static str` column names reach the SQL text, and
//! every value the user typed is a bound parameter (SECURITY.md §4). Rules nest in AND/OR groups,
//! may reference other lists (playlists, folders, smartlists — with cycle detection) and may keep
//! only the top N tracks by a column (`limit`).

use rusqlite::{Connection, OptionalExtension, types::Value as SqlValue};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{
    DbError, Result,
    library::{SortSpec, TrackColumn, order_by},
};

/// Most rules (including groups) in one smartlist.
const MAX_NODES: usize = 200;
/// Deepest group nesting.
const MAX_DEPTH: usize = 8;
/// Most values in one rule, and longest value.
const MAX_VALUES: usize = 100;
/// Longest value (a saved search is up to 500 characters, like the search box).
const MAX_VALUE_LEN: usize = 500;
/// Deepest chain of smartlists referencing smartlists.
const MAX_REF_DEPTH: usize = 8;
/// Largest `limit`.
const MAX_LIMIT: u32 = 100_000;
const DAY_MS: i64 = 86_400_000;
/// Longest regular expression a rule may use, and its compiled-size cap.
const MAX_REGEX: usize = 500;
const REGEX_SIZE: usize = 1 << 20;

/// Case-insensitive regex with the size caps (the `regex` crate matches in linear time).
fn build_regex(pattern: &str) -> std::result::Result<regex::Regex, regex::Error> {
    regex::RegexBuilder::new(pattern)
        .case_insensitive(true)
        .size_limit(REGEX_SIZE)
        .build()
}

/// Registers `regexp(pattern, text)`, which SQLite calls for `text REGEXP pattern`. The pattern
/// is compiled once per statement. Bad patterns match nothing (they are refused when a rule is
/// saved; this only guards a hand-edited database).
pub(crate) fn register_regexp(conn: &Connection) -> rusqlite::Result<()> {
    use rusqlite::functions::FunctionFlags;
    use rusqlite::types::ValueRef;
    type BoxError = Box<dyn std::error::Error + Send + Sync + 'static>;
    conn.create_scalar_function(
        "regexp",
        2,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let re = ctx.get_or_create_aux(
                0,
                |v| -> std::result::Result<Option<regex::Regex>, BoxError> {
                    let pattern = v.as_str()?;
                    Ok((pattern.len() <= MAX_REGEX)
                        .then(|| build_regex(pattern).ok())
                        .flatten())
                },
            )?;
            let Some(re) = re.as_ref() else {
                return Ok(false);
            };
            Ok(match ctx.get_raw(1) {
                ValueRef::Text(t) => std::str::from_utf8(t).is_ok_and(|s| re.is_match(s)),
                _ => false,
            })
        },
    )
}

/// How the rules of a list or group combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    All,
    Any,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SmartRules {
    #[serde(rename = "match")]
    pub matching: Match,
    pub rules: Vec<SmartNode>,
    /// Keep only the first `count` tracks by `by` (PL-06).
    #[serde(default)]
    pub limit: Option<SmartLimit>,
}

/// A rule or a nested group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SmartNode {
    Rule(SmartRule),
    Group(SmartGroup),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SmartGroup {
    #[serde(rename = "match")]
    pub matching: Match,
    pub rules: Vec<SmartNode>,
}

/// `field op values`. Values are text as typed (numbers, `8A`, color names, list/tag ids) and are
/// parsed per field in Rust.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SmartRule {
    pub field: SmartField,
    pub op: SmartOp,
    #[serde(default)]
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SmartLimit {
    pub count: u32,
    pub by: TrackColumn,
    pub descending: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SmartField {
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
    Location,
    /// The file name only (no folders).
    FileName,
    Bpm,
    Year,
    Rating,
    Energy,
    Danceability,
    Popularity,
    Happiness,
    /// Seconds.
    Duration,
    Bitrate,
    PlayCount,
    DateAdded,
    LastPlayed,
    DateArchived,
    Key,
    Color,
    Tag,
    /// In / not in other lists (PL-06).
    Playlist,
    Missing,
    HasArt,
    /// A saved search in the library's query syntax (`bpm:120-128 key:8A tag:vocal`), compiled by
    /// the same parser as the search box (PL-11).
    Search,
}

/// What kind of value a field holds; decides its operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Date,
    Key,
    Color,
    Tag,
    List,
    Flag,
    /// A search query (one text value).
    Query,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SmartOp {
    Is,
    IsNot,
    Contains,
    NotContains,
    StartsWith,
    EndsWith,
    /// Regular expression, case-insensitive.
    Matches,
    IsEmpty,
    IsNotEmpty,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Between,
    InLastDays,
    NotInLastDays,
    /// Calendar week (Monday first), month or year of today, local time.
    ThisWeek,
    ThisMonth,
    ThisYear,
    CompatibleWith,
    HasAny,
    HasAll,
    HasNone,
    In,
    NotIn,
    IsTrue,
    IsFalse,
}

/// A field and the operators it accepts, for the rule editor.
#[derive(Debug, Clone, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SmartFieldInfo {
    pub field: SmartField,
    pub kind: FieldKind,
    pub ops: Vec<SmartOp>,
}

const ALL_FIELDS: &[SmartField] = &[
    SmartField::Title,
    SmartField::Artist,
    SmartField::Remixer,
    SmartField::Album,
    SmartField::AlbumArtist,
    SmartField::Label,
    SmartField::Genre,
    SmartField::Composer,
    SmartField::Grouping,
    SmartField::Comment,
    SmartField::Mix,
    SmartField::Producer,
    SmartField::Lyricist,
    SmartField::Publisher,
    SmartField::Comment2,
    SmartField::Extra1,
    SmartField::Extra2,
    SmartField::Format,
    SmartField::Location,
    SmartField::FileName,
    SmartField::Bpm,
    SmartField::Year,
    SmartField::Rating,
    SmartField::Energy,
    SmartField::Danceability,
    SmartField::Popularity,
    SmartField::Happiness,
    SmartField::Duration,
    SmartField::Bitrate,
    SmartField::PlayCount,
    SmartField::DateAdded,
    SmartField::LastPlayed,
    SmartField::DateArchived,
    SmartField::Key,
    SmartField::Color,
    SmartField::Tag,
    SmartField::Playlist,
    SmartField::Missing,
    SmartField::HasArt,
    SmartField::Search,
];

impl SmartField {
    pub fn kind(self) -> FieldKind {
        match self {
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
            | Self::Format
            | Self::Location
            | Self::FileName => FieldKind::Text,
            Self::Bpm
            | Self::Year
            | Self::Rating
            | Self::Energy
            | Self::Danceability
            | Self::Popularity
            | Self::Happiness
            | Self::Duration
            | Self::Bitrate
            | Self::PlayCount => FieldKind::Number,
            Self::DateAdded | Self::LastPlayed | Self::DateArchived => FieldKind::Date,
            Self::Key => FieldKind::Key,
            Self::Color => FieldKind::Color,
            Self::Tag => FieldKind::Tag,
            Self::Playlist => FieldKind::List,
            Self::Missing | Self::HasArt => FieldKind::Flag,
            Self::Search => FieldKind::Query,
        }
    }

    /// Column expression over `track t` (closed set, safe to interpolate).
    fn column(self) -> &'static str {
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
            Self::Format => "t.format",
            Self::Location => "t.path",
            // Text after the last '/': rtrim removes the name, what's left is the folder.
            Self::FileName => "substr(t.path, length(rtrim(t.path, replace(t.path, '/', ''))) + 1)",
            Self::Bpm => "t.bpm",
            Self::Year => "t.year",
            Self::Rating => "t.rating",
            Self::Energy => "t.energy",
            Self::Danceability => "t.danceability",
            Self::Popularity => "t.popularity",
            Self::Happiness => "t.happiness",
            Self::Duration => "t.duration_ms",
            Self::Bitrate => "t.bitrate",
            Self::PlayCount => "t.play_count",
            Self::DateAdded => "t.date_added",
            Self::LastPlayed => "t.last_played",
            Self::DateArchived => "t.date_archived",
            Self::Key => "t.key_camelot",
            Self::Color => "t.color",
            Self::Missing => "t.missing",
            Self::HasArt => "nullif(t.art_sha, '')",
            Self::Tag | Self::Playlist | Self::Search => "t.id",
        }
    }
}

impl FieldKind {
    pub fn ops(self) -> &'static [SmartOp] {
        use SmartOp as O;
        match self {
            Self::Text => &[
                O::Contains,
                O::NotContains,
                O::Is,
                O::IsNot,
                O::StartsWith,
                O::EndsWith,
                O::Matches,
                O::IsEmpty,
                O::IsNotEmpty,
            ],
            Self::Number => &[
                O::Between,
                O::Eq,
                O::Ne,
                O::Lt,
                O::Le,
                O::Gt,
                O::Ge,
                O::IsEmpty,
                O::IsNotEmpty,
            ],
            Self::Date => &[
                O::InLastDays,
                O::NotInLastDays,
                O::ThisWeek,
                O::ThisMonth,
                O::ThisYear,
                O::IsEmpty,
                O::IsNotEmpty,
            ],
            Self::Key => &[
                O::CompatibleWith,
                O::Is,
                O::IsNot,
                O::IsEmpty,
                O::IsNotEmpty,
            ],
            Self::Color => &[O::Is, O::IsNot, O::IsEmpty, O::IsNotEmpty],
            Self::Tag => &[O::HasAny, O::HasAll, O::HasNone],
            Self::List => &[O::In, O::NotIn],
            Self::Flag => &[O::IsTrue, O::IsFalse],
            Self::Query => &[O::Matches],
        }
    }
}

/// Every field with its operators, in editor order.
pub fn fields() -> Vec<SmartFieldInfo> {
    ALL_FIELDS
        .iter()
        .map(|&field| SmartFieldInfo {
            field,
            kind: field.kind(),
            ops: field.kind().ops().to_vec(),
        })
        .collect()
}

/// Checks the shape of a rule set without the database: sizes, nesting, operator/field pairs and
/// that every value parses. References to other lists are checked when compiling.
pub fn validate(rules: &SmartRules) -> Result<()> {
    let mut nodes = 0;
    validate_nodes(&rules.rules, 1, &mut nodes)?;
    if let Some(limit) = rules.limit
        && (limit.count == 0 || limit.count > MAX_LIMIT)
    {
        return Err(DbError::Invalid("limit must be 1–100,000 tracks"));
    }
    Ok(())
}

fn validate_nodes(list: &[SmartNode], depth: usize, nodes: &mut usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(DbError::Invalid("groups are nested too deeply"));
    }
    for node in list {
        *nodes += 1;
        if *nodes > MAX_NODES {
            return Err(DbError::Invalid("too many rules"));
        }
        match node {
            SmartNode::Group(g) => validate_nodes(&g.rules, depth + 1, nodes)?,
            SmartNode::Rule(r) => {
                // Compiling checks values; references need a database, so use a dummy that
                // never resolves one (validated again when the list is saved and read).
                compile_rule(r, &mut Vec::new(), &mut |_| Ok(None))?;
            }
        }
    }
    Ok(())
}

/// Most list references resolved, and most bound values, in one compile (all nesting levels
/// together). Without a budget, a rule set referring many times to big smartlists could build
/// hundreds of millions of values before SQLite refuses the statement.
const MAX_REFS: usize = 1_000;
const MAX_PARAMS: usize = 10_000;

/// State of one compile: the chain of smartlists being expanded (cycle check) and the budget.
#[derive(Debug, Default)]
pub(crate) struct Compile {
    stack: Vec<i64>,
    refs: usize,
    params: usize,
}

impl Compile {
    /// `editing`: the smartlist whose rules these are, so a reference back to it is a cycle.
    pub(crate) fn new(editing: Option<i64>) -> Self {
        Self {
            stack: editing.into_iter().collect(),
            ..Self::default()
        }
    }

    fn spend_params(&mut self, n: usize) -> Result<()> {
        self.params += n;
        if self.params > MAX_PARAMS {
            return Err(DbError::Invalid("smartlist too complex"));
        }
        Ok(())
    }
}

/// Resolves a list reference: `Some(condition over t, params)`, or `None` if the list is gone.
type Resolver<'a> = dyn FnMut(i64) -> Result<Option<(String, Vec<SqlValue>)>> + 'a;

/// Condition over `track t` (with its parameters) for a stored smartlist.
pub(crate) fn compile_list(
    conn: &Connection,
    id: i64,
    ctx: &mut Compile,
) -> Result<(String, Vec<SqlValue>)> {
    let raw: Option<Option<String>> = conn
        .prepare_cached("SELECT smart_rules FROM playlist WHERE id = ?1 AND kind = 'smart'")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    let Some(raw) = raw else {
        return Err(DbError::Invalid("smartlist not found"));
    };
    let rules: SmartRules = match raw {
        Some(json) => serde_json::from_str(&json).map_err(|_| DbError::Invalid("bad smartlist"))?,
        None => SmartRules {
            matching: Match::All,
            rules: Vec::new(),
            limit: None,
        },
    };
    ctx.stack.push(id);
    let out = compile_rules(conn, &rules, ctx);
    ctx.stack.pop();
    out
}

/// Condition over `track t` for a rule set (also used to check a set before saving it).
pub(crate) fn compile_rules(
    conn: &Connection,
    rules: &SmartRules,
    ctx: &mut Compile,
) -> Result<(String, Vec<SqlValue>)> {
    validate(rules)?;
    let mut params = Vec::new();
    let mut resolve = |list: i64| resolve_list(conn, list, ctx);
    // A smartlist without rules is empty (not the whole library).
    let sql = if rules.rules.is_empty() {
        "0".to_owned()
    } else {
        compile_group(rules.matching, &rules.rules, &mut params, &mut resolve)?
    };
    Ok(match rules.limit {
        None => (sql, params),
        Some(limit) => {
            let order = order_by(&[SortSpec {
                column: limit.by,
                descending: limit.descending,
            }]);
            params.push(SqlValue::Integer(i64::from(limit.count)));
            (
                format!("t.id IN (SELECT t.id FROM track t WHERE {sql} ORDER BY {order} LIMIT ?)"),
                params,
            )
        }
    })
}

/// Tracks of another list as a condition over `t`.
fn resolve_list(
    conn: &Connection,
    id: i64,
    ctx: &mut Compile,
) -> Result<Option<(String, Vec<SqlValue>)>> {
    if ctx.stack.contains(&id) {
        return Err(DbError::Invalid("a smartlist can't include itself"));
    }
    ctx.refs += 1;
    if ctx.refs > MAX_REFS {
        return Err(DbError::Invalid("smartlist too complex"));
    }
    if ctx.stack.len() >= MAX_REF_DEPTH {
        return Err(DbError::Invalid(
            "smartlists refer to each other too deeply",
        ));
    }
    let kind: Option<String> = conn
        .prepare_cached("SELECT kind FROM playlist WHERE id = ?1 AND deleted_at IS NULL")?
        .query_row([id], |r| r.get(0))
        .optional()?;
    Ok(match kind.as_deref() {
        None => None,
        Some("playlist") => Some((
            "t.id IN (SELECT track_id FROM playlist_track WHERE playlist_id = ?)".to_owned(),
            vec![SqlValue::Integer(id)],
        )),
        Some("folder") => Some((
            format!(
                "t.id IN (SELECT track_id FROM playlist_track WHERE playlist_id IN ({}))",
                crate::playlists::SUBTREE_PLAYLISTS
            ),
            vec![SqlValue::Integer(id)],
        )),
        Some(_) => {
            let (sql, params) = compile_list(conn, id, ctx)?;
            ctx.spend_params(params.len())?;
            Some((
                format!("t.id IN (SELECT t.id FROM track t WHERE {sql})"),
                params,
            ))
        }
    })
}

fn compile_group(
    matching: Match,
    nodes: &[SmartNode],
    params: &mut Vec<SqlValue>,
    resolve: &mut Resolver<'_>,
) -> Result<String> {
    if nodes.is_empty() {
        return Ok("1".to_owned());
    }
    let mut parts = Vec::with_capacity(nodes.len());
    for node in nodes {
        parts.push(match node {
            SmartNode::Rule(r) => compile_rule(r, params, resolve)?,
            SmartNode::Group(g) => compile_group(g.matching, &g.rules, params, resolve)?,
        });
        if params.len() > MAX_PARAMS {
            return Err(DbError::Invalid("smartlist too complex"));
        }
    }
    let joiner = match matching {
        Match::All => " AND ",
        Match::Any => " OR ",
    };
    Ok(format!("({})", parts.join(joiner)))
}

fn values(rule: &SmartRule, at_least: usize) -> Result<&[String]> {
    if rule.values.len() > MAX_VALUES || rule.values.iter().any(|v| v.len() > MAX_VALUE_LEN) {
        return Err(DbError::Invalid("too many or too long values"));
    }
    if rule.values.len() < at_least
        || rule
            .values
            .iter()
            .take(at_least)
            .any(|v| v.trim().is_empty())
    {
        return Err(DbError::Invalid("a rule is missing its value"));
    }
    Ok(&rule.values)
}

fn first(rule: &SmartRule) -> Result<&str> {
    Ok(values(rule, 1)?.first().map_or("", |v| v.trim()))
}

fn number(field: SmartField, text: &str) -> Result<f64> {
    let n: f64 = text
        .trim()
        .replace(',', ".")
        .parse()
        .map_err(|_| DbError::Invalid("a rule needs a number"))?;
    if !n.is_finite() {
        return Err(DbError::Invalid("a rule needs a number"));
    }
    Ok(if field == SmartField::Duration {
        n * 1000.0
    } else {
        n
    })
}

fn ids(rule: &SmartRule) -> Result<Vec<i64>> {
    values(rule, 1)?
        .iter()
        .map(|v| {
            v.trim()
                .parse::<i64>()
                .map_err(|_| DbError::Invalid("unknown list or tag"))
        })
        .collect()
}

/// `%`/`_`/`\` escaped for `LIKE … ESCAPE '\'`.
fn like_escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

/// Camelot keys that mix with `key`: itself, ±1 on the wheel, and its relative major/minor.
fn compatible_keys(camelot: &str) -> Vec<String> {
    let (num, letter) = camelot.split_at(camelot.len().saturating_sub(1));
    let Ok(n) = num.parse::<u8>() else {
        return vec![camelot.to_owned()];
    };
    let other = if letter == "A" { "B" } else { "A" };
    let wrap = |d: i8| -> u8 {
        let v = (i16::from(n) - 1 + i16::from(d)).rem_euclid(12);
        u8::try_from(v).unwrap_or(0) + 1
    };
    vec![
        format!("{n}{letter}"),
        format!("{}{letter}", wrap(-1)),
        format!("{}{letter}", wrap(1)),
        format!("{n}{other}"),
    ]
}

fn compile_rule(
    rule: &SmartRule,
    params: &mut Vec<SqlValue>,
    resolve: &mut Resolver<'_>,
) -> Result<String> {
    let field = rule.field;
    if !field.kind().ops().contains(&rule.op) {
        return Err(DbError::Invalid(
            "this condition doesn't apply to that field",
        ));
    }
    let col = field.column();
    match (field.kind(), rule.op) {
        (_, SmartOp::IsEmpty) => Ok(format!("({col} IS NULL OR {col} = '')")),
        (_, SmartOp::IsNotEmpty) => Ok(format!("NOT ({col} IS NULL OR {col} = '')")),
        (FieldKind::Text, op) => text_rule(col, op, first(rule)?, params),
        (FieldKind::Number, op) => number_rule(rule, col, op, params),
        (FieldKind::Date, op @ (SmartOp::ThisWeek | SmartOp::ThisMonth | SmartOp::ThisYear)) => {
            // Local midnight at the start of the period, as UTC epoch ms.
            let start = match op {
                SmartOp::ThisWeek => "date('now', 'localtime', '-6 days', 'weekday 1')",
                SmartOp::ThisMonth => "date('now', 'localtime', 'start of month')",
                _ => "date('now', 'localtime', 'start of year')",
            };
            Ok(format!("{col} >= unixepoch({start}, 'utc') * 1000"))
        }
        (FieldKind::Date, op) => date_rule(col, op, first(rule)?, params),
        (FieldKind::Key, op) => key_rule(col, op, first(rule)?, params),
        (FieldKind::Color, op) => {
            let color = cf_core::color::TrackColor::from_name(first(rule)?)
                .ok_or(DbError::Invalid("unknown color"))?;
            params.push(SqlValue::Integer(i64::from(color.rgb())));
            Ok(if op == SmartOp::IsNot {
                format!("({col} IS NULL OR {col} <> ?)")
            } else {
                format!("{col} = ?")
            })
        }
        (FieldKind::Tag, op) => tag_rule(op, &ids(rule)?, params),
        (FieldKind::List, op) => list_rule(op, &ids(rule)?, params, resolve),
        (FieldKind::Query, _) => {
            // Same closed field set, bound values and FTS sanitizing as the search box.
            let filter = crate::query::parse_rule(first(rule)?);
            if filter.conditions.is_empty() {
                return Ok("1".to_owned());
            }
            params.extend(filter.params);
            Ok(format!("({})", filter.conditions.join(" AND ")))
        }
        (FieldKind::Flag, op) => {
            let truthy = if field == SmartField::HasArt {
                format!("{col} IS NOT NULL")
            } else {
                format!("{col} = 1")
            };
            Ok(if op == SmartOp::IsTrue {
                truthy
            } else {
                format!("NOT ({truthy})")
            })
        }
    }
}

fn text_rule(col: &str, op: SmartOp, v: &str, params: &mut Vec<SqlValue>) -> Result<String> {
    let like =
        |pattern: String| -> (String, String) { (format!("{col} LIKE ? ESCAPE '\\'"), pattern) };
    let (sql, value) = match op {
        SmartOp::Is => (format!("{col} = ? COLLATE NOCASE"), v.to_owned()),
        SmartOp::IsNot => (
            format!("coalesce({col}, '') <> ? COLLATE NOCASE"),
            v.to_owned(),
        ),
        SmartOp::Contains => like(format!("%{}%", like_escape(v))),
        SmartOp::NotContains => (
            format!("coalesce({col}, '') NOT LIKE ? ESCAPE '\\'"),
            format!("%{}%", like_escape(v)),
        ),
        SmartOp::StartsWith => like(format!("{}%", like_escape(v))),
        SmartOp::Matches => {
            if v.len() > MAX_REGEX || build_regex(v).is_err() {
                return Err(DbError::Invalid("invalid regular expression"));
            }
            (format!("coalesce({col}, '') REGEXP ?"), v.to_owned())
        }
        SmartOp::EndsWith => like(format!("%{}", like_escape(v))),
        _ => return Err(DbError::Invalid("unsupported condition")),
    };
    params.push(SqlValue::Text(value));
    Ok(sql)
}

fn number_rule(
    rule: &SmartRule,
    col: &str,
    op: SmartOp,
    params: &mut Vec<SqlValue>,
) -> Result<String> {
    if op == SmartOp::Between {
        let v = values(rule, 2)?;
        let a = number(rule.field, v.first().map_or("", String::as_str))?;
        let b = number(rule.field, v.get(1).map_or("", String::as_str))?;
        params.push(SqlValue::Real(a.min(b)));
        params.push(SqlValue::Real(a.max(b)));
        return Ok(format!("{col} BETWEEN ? AND ?"));
    }
    params.push(SqlValue::Real(number(rule.field, first(rule)?)?));
    Ok(match op {
        SmartOp::Eq => format!("{col} = ?"),
        SmartOp::Ne => format!("({col} IS NULL OR {col} <> ?)"),
        SmartOp::Lt => format!("{col} < ?"),
        SmartOp::Le => format!("{col} <= ?"),
        SmartOp::Gt => format!("{col} > ?"),
        SmartOp::Ge => format!("{col} >= ?"),
        _ => return Err(DbError::Invalid("unsupported condition")),
    })
}

fn date_rule(col: &str, op: SmartOp, v: &str, params: &mut Vec<SqlValue>) -> Result<String> {
    let days: i64 = v
        .parse()
        .ok()
        .filter(|d| (0..=36_500).contains(d))
        .ok_or(DbError::Invalid("days must be 0–36,500"))?;
    params.push(SqlValue::Integer(days * DAY_MS));
    let since = "(unixepoch() * 1000 - ?)";
    Ok(if op == SmartOp::InLastDays {
        format!("{col} >= {since}")
    } else {
        format!("({col} IS NULL OR {col} < {since})")
    })
}

fn key_rule(col: &str, op: SmartOp, v: &str, params: &mut Vec<SqlValue>) -> Result<String> {
    let key = cf_core::key::parse_key(v).ok_or(DbError::Invalid("unknown key"))?;
    let keys = if op == SmartOp::CompatibleWith {
        compatible_keys(key.camelot)
    } else {
        vec![key.camelot.to_owned()]
    };
    let marks = vec!["?"; keys.len()].join(", ");
    params.extend(keys.into_iter().map(SqlValue::Text));
    Ok(if op == SmartOp::IsNot {
        format!("coalesce({col}, '') NOT IN ({marks})")
    } else {
        format!("{col} IN ({marks})")
    })
}

fn tag_rule(op: SmartOp, tags: &[i64], params: &mut Vec<SqlValue>) -> Result<String> {
    params.push(SqlValue::Text(serde_json::to_string(tags)?));
    let any = "EXISTS (SELECT 1 FROM track_tag tt WHERE tt.track_id = t.id \
               AND tt.tag_id IN (SELECT value FROM json_each(?)))";
    Ok(match op {
        SmartOp::HasAny => any.to_owned(),
        SmartOp::HasNone => format!("NOT {any}"),
        SmartOp::HasAll => {
            params.push(SqlValue::Integer(
                i64::try_from(tags.len()).unwrap_or(i64::MAX),
            ));
            "(SELECT count(DISTINCT tt.tag_id) FROM track_tag tt WHERE tt.track_id = t.id \
             AND tt.tag_id IN (SELECT value FROM json_each(?))) = ?"
                .to_owned()
        }
        _ => return Err(DbError::Invalid("unsupported condition")),
    })
}

fn list_rule(
    op: SmartOp,
    lists: &[i64],
    params: &mut Vec<SqlValue>,
    resolve: &mut Resolver<'_>,
) -> Result<String> {
    // The same list twice adds nothing: resolve each once.
    let mut lists = lists.to_vec();
    lists.sort_unstable();
    lists.dedup();
    let mut parts = Vec::new();
    for id in lists {
        if let Some((sql, p)) = resolve(id)? {
            parts.push(sql);
            params.extend(p);
        }
    }
    // A deleted or missing list contributes no tracks.
    let any = if parts.is_empty() {
        "0".to_owned()
    } else {
        format!("({})", parts.join(" OR "))
    };
    Ok(if op == SmartOp::NotIn {
        format!("NOT {any}")
    } else {
        any
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn rule(field: SmartField, op: SmartOp, values: &[&str]) -> SmartNode {
        SmartNode::Rule(SmartRule {
            field,
            op,
            values: values.iter().map(|v| (*v).to_owned()).collect(),
        })
    }

    #[test]
    fn compiles_with_bound_values() {
        let mut params = Vec::new();
        let sql = compile_group(
            Match::All,
            &[
                rule(SmartField::Bpm, SmartOp::Between, &["128", "120"]),
                rule(SmartField::Title, SmartOp::Contains, &["50%'; DROP"]),
                SmartNode::Group(SmartGroup {
                    matching: Match::Any,
                    rules: vec![
                        rule(SmartField::Key, SmartOp::CompatibleWith, &["Am"]),
                        rule(SmartField::Missing, SmartOp::IsTrue, &[]),
                    ],
                }),
            ],
            &mut params,
            &mut |_| Ok(None),
        )
        .unwrap();
        assert!(!sql.contains("DROP"));
        assert_eq!(sql.matches('?').count(), params.len());
        assert_eq!(params[0], SqlValue::Real(120.0));
        assert_eq!(params[2], SqlValue::Text("%50\\%'; DROP%".to_owned()));
        assert!(sql.contains(" OR "));
    }

    #[test]
    fn camelot_neighbours_wrap() {
        assert_eq!(compatible_keys("12A"), ["12A", "11A", "1A", "12B"]);
        assert_eq!(compatible_keys("1B"), ["1B", "12B", "2B", "1A"]);
    }

    #[test]
    fn rejects_bad_shapes() {
        let bad = |node| {
            validate(&SmartRules {
                matching: Match::All,
                rules: vec![node],
                limit: None,
            })
            .is_err()
        };
        assert!(bad(rule(SmartField::Bpm, SmartOp::Contains, &["1"])));
        assert!(bad(rule(SmartField::Bpm, SmartOp::Between, &["1"])));
        assert!(bad(rule(SmartField::Key, SmartOp::Is, &["H#"])));
        let mut deep = rule(SmartField::Title, SmartOp::IsEmpty, &[]);
        for _ in 0..MAX_DEPTH {
            deep = SmartNode::Group(SmartGroup {
                matching: Match::All,
                rules: vec![deep],
            });
        }
        assert!(bad(deep));
    }
}

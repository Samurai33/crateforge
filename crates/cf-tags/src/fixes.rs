//! Smart Fixes (FIX-01/02/07): pure functions that suggest tag changes for one track.
//!
//! Each fix reads a [`FixInput`] and returns the fields it would change, or nothing. Fixes never
//! touch files or the database: the caller previews the changes and applies the ones the user
//! keeps as one undoable action. Patterns are compiled once; the `regex` crate matches in linear
//! time, so a hostile tag can't stall a scan.

use std::sync::LazyLock;

use rayon::prelude::*;
use regex::Regex;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Text fields a fix may read or change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FixField {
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
    Year,
    Bpm,
    Mix,
}

/// One track's fields, as the fixes see them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FixInput {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub remixer: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub label: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    pub grouping: Option<String>,
    pub comment: Option<String>,
    pub year: Option<i64>,
    pub bpm: Option<f64>,
    pub mix: Option<String>,
    /// Release date text (`2019`, `2019-05-03`), for "year from date".
    pub release_date: Option<String>,
    /// File name without folder or extension, for "tags from file name".
    pub file_stem: Option<String>,
}

impl FixInput {
    fn text(&self, field: FixField) -> Option<&str> {
        match field {
            FixField::Title => self.title.as_deref(),
            FixField::Artist => self.artist.as_deref(),
            FixField::Remixer => self.remixer.as_deref(),
            FixField::Album => self.album.as_deref(),
            FixField::AlbumArtist => self.album_artist.as_deref(),
            FixField::Label => self.label.as_deref(),
            FixField::Genre => self.genre.as_deref(),
            FixField::Composer => self.composer.as_deref(),
            FixField::Grouping => self.grouping.as_deref(),
            FixField::Comment => self.comment.as_deref(),
            FixField::Mix => self.mix.as_deref(),
            FixField::Year | FixField::Bpm => None,
        }
    }
}

/// A suggested value for one field (`None` clears it).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FieldChange {
    pub field: FixField,
    pub old: Option<String>,
    pub new: Option<String>,
}

/// Every built-in fix, in the order the Quick Fixes list shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FixId {
    TrimWhitespace,
    RemoveOriginalMix,
    ExtractFeatFromTitle,
    NormalizeFeat,
    ExtractRemixer,
    ArtistTitleFromFilename,
    SplitArtistInTitle,
    RemoveTrackNumberPrefix,
    RemoveKeyBpmPrefix,
    RemoveCatalogNumber,
    RemoveUrlsJunk,
    FixEncoding,
    ReplaceUnderscores,
    TrimSymbols,
    FixCasing,
    RemoveEmptyBrackets,
    UnifyBrackets,
    GenreNormalize,
    BpmHalveDouble,
    BpmRound,
    ExtractMix,
    YearFromDate,
    YearInvalid,
    FillAlbumArtist,
    CommentCleanup,
    RemoveDupArtists,
}

pub const ALL_FIXES: &[FixId] = &[
    FixId::TrimWhitespace,
    FixId::RemoveOriginalMix,
    FixId::ExtractFeatFromTitle,
    FixId::NormalizeFeat,
    FixId::ExtractRemixer,
    FixId::ArtistTitleFromFilename,
    FixId::SplitArtistInTitle,
    FixId::RemoveTrackNumberPrefix,
    FixId::RemoveKeyBpmPrefix,
    FixId::RemoveCatalogNumber,
    FixId::RemoveUrlsJunk,
    FixId::FixEncoding,
    FixId::ReplaceUnderscores,
    FixId::TrimSymbols,
    FixId::FixCasing,
    FixId::RemoveEmptyBrackets,
    FixId::UnifyBrackets,
    FixId::GenreNormalize,
    FixId::BpmHalveDouble,
    FixId::BpmRound,
    FixId::ExtractMix,
    FixId::YearFromDate,
    FixId::YearInvalid,
    FixId::FillAlbumArtist,
    FixId::CommentCleanup,
    FixId::RemoveDupArtists,
];

/// The text fields most fixes clean.
const NAME_FIELDS: &[FixField] = &[
    FixField::Title,
    FixField::Artist,
    FixField::Remixer,
    FixField::Album,
    FixField::AlbumArtist,
    FixField::Label,
];
const ALL_TEXT: &[FixField] = &[
    FixField::Title,
    FixField::Artist,
    FixField::Remixer,
    FixField::Album,
    FixField::AlbumArtist,
    FixField::Label,
    FixField::Genre,
    FixField::Composer,
    FixField::Grouping,
    FixField::Comment,
];

/// BPM range DJ music is expected in; outside it, halving/doubling is suggested.
const BPM_MIN: f64 = 70.0;
const BPM_MAX: f64 = 200.0;

fn re(pattern: &str) -> Option<Regex> {
    Regex::new(pattern).ok()
}

macro_rules! lazy_re {
    ($name:ident, $pattern:expr) => {
        static $name: LazyLock<Option<Regex>> = LazyLock::new(|| re($pattern));
    };
}

lazy_re!(MIX_BRACKET_TAIL, r"\s*[\(\[]([^\(\)\[\]]+)[\)\]]\s*$");
lazy_re!(MIX_DASH_TAIL, r"\s+[-–]\s+([^-–\(\)\[\]]+)$");
lazy_re!(RELEASE_YEAR, r"^\s*(\d{4})(?:\D|$)");
lazy_re!(SPACES, r"\s{2,}");
lazy_re!(
    ORIGINAL_MIX,
    r"(?i)\s*(?:[\(\[]\s*original(?:\s+mix)?\s*[\)\]]|\s-\s*original\s+mix\s*$)"
);
lazy_re!(
    FEAT_IN_TITLE,
    r"(?i)\s*[\(\[]?\s*\b(?:feat\.?|ft\.?|featuring)\s+([^\)\]]+?)\s*[\)\]]?\s*$"
);
lazy_re!(FEAT_WORD, r"(?i)\b(?:ft\.?|featuring|feat)(?:\s|$)");
lazy_re!(
    REMIXER,
    r"(?i)[\(\[]\s*([^\(\)\[\]]+?)\s+(?:remix|rmx|re-?edit|edit|rework|bootleg|flip|dub)\s*[\)\]]"
);
// A space after the separator is required, so "4.20 Blaze" or "1999" stay.
lazy_re!(TRACK_NUMBER, r"^\s*\d{1,3}\s*(?:[-.)]|–)\s+(\S.*)$");
// Mixed In Key and similar: "1A - 128 - Title", "8A - Title", "1A - 7 - Title", "(8A) Title".
lazy_re!(
    KEY_PREFIX,
    // Bracketed key (separator optional) or a bare key that must be followed by a separator, so a
    // title like "2B Or Not 2B" is left alone.
    r"(?i)^\s*(?:[\(\[]\s*(?:1[0-2]|0?[1-9])[AB](?:\s*[-–|/ ]\s*\d{2,3}(?:\.\d+)?)?\s*[\)\]]\s*[-–|]?\s*|(?:1[0-2]|0?[1-9])[AB](?:\s*[-–|/]\s*\d{2,3}(?:\.\d+)?)?(?:\s*[-–|/]\s*(?:10|[1-9]))?\s*[-–|]\s*)"
);
lazy_re!(BPM_PREFIX, r"(?i)^\s*\d{2,3}(?:\.\d+)?\s*bpm\s*[-–|]\s*");
lazy_re!(
    KEY_IN_BRACKETS,
    r"(?i)\s*[\(\[]\s*(?:1[0-2]|0?[1-9])[AB](?:\s*[-–|/ ]\s*\d{2,3}(?:\.\d+)?)?\s*[\)\]]"
);
lazy_re!(CATALOG, r"\s*\[[A-Z]{2,8}\s?-?\d{2,6}[A-Z]?\]\s*$");
lazy_re!(
    URL,
    r"(?i)\s*[\(\[]?\s*(?:https?://|www\.)\S+?\s*[\)\]]?(?:\s|$)|\s*[\(\[]?\b[a-z0-9-]+\.(?:com|net|org|ru|io|fm|to|co|info|biz)\b[\)\]]?"
);
lazy_re!(
    PROMO,
    r"(?i)\s*[\(\[]\s*(?:free\s*(?:dl|download)|out\s+now|exclusive|promo(?:\s+only)?|preview|snippet|djcity|bpm\s*supreme|zipdj|club\s*killers|dj\s*pool|clubkillers|mp3\s*download)\s*[\)\]]"
);
lazy_re!(EMPTY_BRACKETS, r"\s*(?:\(\s*\)|\[\s*\]|\{\s*\})");
lazy_re!(
    SQUARE_VERSION,
    r"(?i)\[([^\[\]]*\b(?:mix|remix|edit|version|dub|vip|rework|bootleg|instrumental|acapella|extended|radio)\b[^\[\]]*)\]"
);
lazy_re!(
    COMMENT_JUNK,
    r"(?i)(?:visit|downloaded\s+(?:from|at)|purchased\s+(?:at|from)|ripped\s+by|encoded\s+by|uploaded\s+by|get\s+more\s+at|www\.|https?://)"
);
lazy_re!(
    HTML_ENTITY,
    r"&(?:amp|quot|apos|lt|gt|nbsp|#\d{1,6}|#x[0-9a-fA-F]{1,6});"
);

fn sub<'a>(re: &LazyLock<Option<Regex>>, text: &'a str, with: &str) -> std::borrow::Cow<'a, str> {
    match re.as_ref() {
        Some(re) => re.replace_all(text, with),
        None => std::borrow::Cow::Borrowed(text),
    }
}

fn is_match(re: &LazyLock<Option<Regex>>, text: &str) -> bool {
    re.as_ref().is_some_and(|re| re.is_match(text))
}

/// Trim + collapse runs of whitespace.
fn tidy(text: &str) -> String {
    sub(&SPACES, text.trim(), " ").into_owned()
}

/// Empty after tidying → `None`.
fn non_empty(text: impl AsRef<str>) -> Option<String> {
    let t = tidy(text.as_ref());
    (!t.is_empty()).then_some(t)
}

/// A change if `new` differs from the field's current text.
fn change(input: &FixInput, field: FixField, new: Option<String>) -> Option<FieldChange> {
    let old = input.text(field).map(str::to_owned);
    (old != new).then_some(FieldChange { field, old, new })
}

/// Applies `f` to each listed text field that has a value.
fn each_text(
    input: &FixInput,
    fields: &[FixField],
    f: impl Fn(&str) -> Option<String>,
) -> Vec<FieldChange> {
    fields
        .iter()
        .filter_map(|&field| {
            let current = input.text(field)?;
            change(input, field, f(current))
        })
        .collect()
}

const SMALL_WORDS: &[&str] = &[
    "a", "an", "and", "as", "at", "but", "by", "for", "in", "nor", "of", "on", "or", "the", "to",
    "vs", "vs.", "x", "with", "de", "da", "do", "la", "le", "el", "y", "e",
];
const KEEP_UPPER: &[&str] = &[
    "DJ", "MC", "UK", "USA", "EP", "LP", "VIP", "BPM", "NYC", "LA", "TV", "OK", "II", "III", "IV",
    "VI", "VII", "VIII", "IX", "XI", "XII", "ID", "RMX",
];

/// Title Case for strings typed in all caps or all lowercase, keeping acronyms and small words.
pub(crate) fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut first = true;
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let bare: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
        let upper = bare.to_uppercase();
        if KEEP_UPPER.contains(&upper.as_str()) {
            out.push_str(&word.to_uppercase());
        } else if !first && SMALL_WORDS.contains(&word.to_lowercase().as_str()) {
            out.push_str(&word.to_lowercase());
        } else if word.to_lowercase() == "feat." || word.to_lowercase() == "feat" {
            out.push_str("feat.");
        } else {
            // Capitalize each letter that starts a word part ("drum-n-bass" → "Drum-N-Bass").
            let mut start = true;
            for c in word.chars() {
                if c.is_alphanumeric() {
                    if start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    start = false;
                } else {
                    out.push(c);
                    start = c == '-' || c == '(' || c == '[' || c == '/' || c == '"';
                }
            }
        }
        first = word.ends_with(['(', '[', '-']) || word.is_empty() && first;
    }
    out
}

/// All letters the same case and at least three of them (so "DJ" or "ok" stay).
fn needs_casing(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 3
        && (letters.iter().all(|c| c.is_uppercase()) || letters.iter().all(|c| c.is_lowercase()))
}

/// Mojibake repair: text that is UTF-8 bytes decoded as Latin-1 (`CafÃ©` → `Café`).
fn repair_mojibake(text: &str) -> Option<String> {
    if !text.contains(['Ã', 'Â', 'â', 'Å', 'Ð']) {
        return None;
    }
    let bytes: Option<Vec<u8>> = text
        .chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect();
    let fixed = String::from_utf8(bytes?).ok()?;
    (fixed != text).then_some(fixed)
}

fn decode_entities(text: &str) -> String {
    let Some(re) = HTML_ENTITY.as_ref() else {
        return text.to_owned();
    };
    re.replace_all(text, |caps: &regex::Captures<'_>| {
        let m = caps.get(0).map_or("", |m| m.as_str());
        let inner = &m[1..m.len() - 1];
        match inner {
            "amp" => "&".to_owned(),
            "quot" => "\"".to_owned(),
            "apos" => "'".to_owned(),
            "lt" => "<".to_owned(),
            "gt" => ">".to_owned(),
            "nbsp" => " ".to_owned(),
            n => {
                let code = n
                    .strip_prefix("#x")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()));
                code.and_then(char::from_u32)
                    .filter(|c| !c.is_control())
                    .map_or_else(|| m.to_owned(), String::from)
            }
        }
    })
    .into_owned()
}

/// Canonical spellings for common genres, matched ignoring case, spaces and punctuation.
const GENRES: &[&str] = &[
    "Afro House",
    "Bass House",
    "Breakbeat",
    "Dancehall",
    "Deep House",
    "Disco",
    "Drum & Bass",
    "Dubstep",
    "Electro House",
    "Electronica",
    "Funk",
    "Future House",
    "Garage",
    "Hard Techno",
    "Hardstyle",
    "Hip-Hop",
    "House",
    "Indie Dance",
    "Jackin House",
    "Melodic House & Techno",
    "Minimal / Deep Tech",
    "Nu Disco",
    "Organic House",
    "Pop",
    "Progressive House",
    "R&B",
    "Reggaeton",
    "Soulful House",
    "Tech House",
    "Techno",
    "Trance",
    "Trap",
    "UK Garage",
];

fn genre_key(text: &str) -> String {
    // "Drum-n-Bass", "drum & bass", "Drum and Bass" → "drum&bass"; "Hip-Hop" → "hiphop".
    let mut s = format!(" {} ", text.to_lowercase().replace(['-', '_', '/'], " "));
    for joiner in [" and ", " n ", " 'n' ", " & "] {
        s = s.replace(joiner, " & ");
    }
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '&')
        .collect()
}

fn canonical_genre(text: &str) -> Option<&'static str> {
    static KEYS: LazyLock<Vec<(String, &'static str)>> =
        LazyLock::new(|| GENRES.iter().map(|g| (genre_key(g), *g)).collect());
    let key = genre_key(text);
    KEYS.iter().find(|(k, _)| *k == key).map(|(_, g)| *g)
}

/// The changes one fix suggests for one track (empty = nothing to do).
pub fn suggest(fix: FixId, t: &FixInput) -> Vec<FieldChange> {
    match fix {
        FixId::TrimWhitespace => each_text(t, ALL_TEXT, |v| non_empty(v)),
        FixId::RemoveOriginalMix => each_text(t, &[FixField::Title], |v| {
            non_empty(sub(&ORIGINAL_MIX, v, ""))
        }),
        FixId::ExtractFeatFromTitle => extract_feat(t),
        FixId::NormalizeFeat => each_text(t, &[FixField::Artist, FixField::Title], |v| {
            non_empty(sub(&FEAT_WORD, v, "feat. ").replace("feat. .", "feat."))
        }),
        FixId::ExtractRemixer => extract_remixer(t),
        FixId::ArtistTitleFromFilename => from_filename(t),
        FixId::SplitArtistInTitle => split_title(t),
        FixId::RemoveTrackNumberPrefix => each_text(t, &[FixField::Title], |v| {
            TRACK_NUMBER
                .as_ref()
                .and_then(|re| re.captures(v))
                .and_then(|c| c.get(1))
                .map_or_else(|| Some(v.to_owned()), |m| non_empty(m.as_str()))
        }),
        FixId::RemoveKeyBpmPrefix => each_text(t, &[FixField::Title, FixField::Artist], |v| {
            let without_key = sub(&KEY_PREFIX, v, "");
            let without_bpm = sub(&BPM_PREFIX, &without_key, "");
            let cleaned = sub(&KEY_IN_BRACKETS, &without_bpm, "").into_owned();
            // Never empty a field: "8A" alone may be a real title.
            non_empty(cleaned).or_else(|| Some(v.to_owned()))
        }),
        FixId::RemoveCatalogNumber => each_text(t, &[FixField::Title, FixField::Album], |v| {
            non_empty(sub(&CATALOG, v, "")).or_else(|| Some(v.to_owned()))
        }),
        FixId::RemoveUrlsJunk => each_text(t, NAME_FIELDS, |v| {
            let no_promo = sub(&PROMO, v, "");
            non_empty(sub(&URL, &no_promo, " "))
        }),
        FixId::FixEncoding => each_text(t, ALL_TEXT, |v| {
            let repaired = repair_mojibake(v).unwrap_or_else(|| v.to_owned());
            non_empty(decode_entities(&repaired))
        }),
        FixId::ReplaceUnderscores => each_text(t, NAME_FIELDS, |v| {
            if v.contains('_') || v.contains("%20") {
                non_empty(v.replace("%20", " ").replace('_', " "))
            } else {
                Some(v.to_owned())
            }
        }),
        FixId::TrimSymbols => each_text(t, NAME_FIELDS, trim_symbols),
        FixId::FixCasing => each_text(t, CASED_FIELDS, |v| {
            Some(if needs_casing(v) {
                title_case(v)
            } else {
                v.to_owned()
            })
        }),
        FixId::RemoveEmptyBrackets => each_text(t, NAME_FIELDS, |v| {
            non_empty(sub(&EMPTY_BRACKETS, v, "")).or_else(|| Some(v.to_owned()))
        }),
        FixId::UnifyBrackets => each_text(t, &[FixField::Title], |v| {
            Some(sub(&SQUARE_VERSION, v, "($1)").into_owned())
        }),
        FixId::GenreNormalize => each_text(t, &[FixField::Genre], |v| {
            Some(canonical_genre(v).map_or_else(|| v.to_owned(), str::to_owned))
        }),
        FixId::BpmHalveDouble => bpm_fix(t),
        FixId::BpmRound => bpm_round(t),
        FixId::ExtractMix => extract_mix(t),
        FixId::YearFromDate => year_from_date(t),
        FixId::YearInvalid => match t.year {
            Some(y) if !(1900..=2100).contains(&y) => vec![FieldChange {
                field: FixField::Year,
                old: Some(y.to_string()),
                new: None,
            }],
            _ => Vec::new(),
        },
        FixId::FillAlbumArtist => match (&t.album, &t.album_artist, &t.artist) {
            (Some(_), None, Some(artist)) => change(t, FixField::AlbumArtist, Some(artist.clone()))
                .into_iter()
                .collect(),
            _ => Vec::new(),
        },
        FixId::CommentCleanup => each_text(t, &[FixField::Comment], comment_cleanup),
        FixId::RemoveDupArtists => each_text(t, &[FixField::Artist], |v| Some(dedupe_artists(v))),
    }
}

const CASED_FIELDS: &[FixField] = &[
    FixField::Title,
    FixField::Artist,
    FixField::Remixer,
    FixField::Album,
    FixField::AlbumArtist,
    FixField::Genre,
];

/// Junk symbols at the edges; keeps a trailing "..." (a real title style) and leading dots of names
/// like ".anxious". Never empties the field.
fn trim_symbols(v: &str) -> Option<String> {
    let junk = |c: char| "-_.*~|#=+,;:/\\".contains(c);
    let start = v.trim_start_matches(|c: char| junk(c) && c != '.' || c.is_whitespace());
    let end = if start.ends_with("...") {
        start.trim_end()
    } else {
        start.trim_end_matches(|c: char| junk(c) || c.is_whitespace())
    };
    non_empty(end).or_else(|| Some(v.to_owned()))
}

/// Drops the lines (or `|`-separated parts) of a comment that carry rip/download junk.
fn comment_cleanup(v: &str) -> Option<String> {
    if !is_match(&COMMENT_JUNK, v) {
        return Some(v.to_owned());
    }
    let kept: Vec<&str> = v
        .split(['\n', '|'])
        .map(str::trim)
        .filter(|part| !part.is_empty() && !is_match(&COMMENT_JUNK, part))
        .collect();
    non_empty(kept.join(" | "))
}

fn extract_feat(t: &FixInput) -> Vec<FieldChange> {
    let (Some(title), Some(re)) = (t.title.as_deref(), FEAT_IN_TITLE.as_ref()) else {
        return Vec::new();
    };
    let Some(caps) = re.captures(title) else {
        return Vec::new();
    };
    let (Some(whole), Some(guest)) = (caps.get(0), caps.get(1)) else {
        return Vec::new();
    };
    let guest = tidy(guest.as_str());
    let new_title = non_empty(&title[..whole.start()]);
    if new_title.is_none() || guest.is_empty() {
        return Vec::new();
    }
    let artist = t.artist.clone().unwrap_or_default();
    let new_artist = if artist.to_lowercase().contains(&guest.to_lowercase()) {
        Some(artist.clone()).filter(|a| !a.is_empty())
    } else if artist.is_empty() {
        None
    } else {
        Some(format!("{artist} feat. {guest}"))
    };
    let mut out: Vec<FieldChange> = change(t, FixField::Title, new_title).into_iter().collect();
    if new_artist.is_some() {
        out.extend(change(t, FixField::Artist, new_artist));
    }
    out
}

/// Descriptive words of a mix name. A phrase made only of these (ending in a mix noun) is a mix,
/// never a person: "(Extended Mix)", "- Dub Mix", "(Club Edit)", "(VIP)".
const MIX_WORDS: &[&str] = &[
    "extended",
    "club",
    "radio",
    "dub",
    "instrumental",
    "acapella",
    "a",
    "cappella",
    "vocal",
    "short",
    "long",
    "clean",
    "dirty",
    "intro",
    "main",
    "album",
    "dj",
    "tool",
    "mix",
    "edit",
    "version",
    "vip",
    "original",
    "mashup",
];
const MIX_NOUNS: &[&str] = &["mix", "edit", "version", "vip", "dub"];

fn words_all_in(text: &str, set: &[&str]) -> bool {
    let mut any = false;
    for w in text.split_whitespace() {
        any = true;
        if !set.contains(&w.to_lowercase().as_str()) {
            return false;
        }
    }
    any
}

fn is_mix_phrase(phrase: &str) -> bool {
    // "Original Mix" belongs to RemoveOriginalMix, which wins.
    !phrase.to_lowercase().contains("original")
        && words_all_in(phrase, MIX_WORDS)
        && phrase
            .split_whitespace()
            .next_back()
            .is_some_and(|w| MIX_NOUNS.contains(&w.to_lowercase().as_str()))
}

/// "Song (Extended Mix)" → title "Song", mix "Extended Mix" (only when Mix is empty).
fn extract_mix(t: &FixInput) -> Vec<FieldChange> {
    if t.mix.as_deref().is_some_and(|m| !m.trim().is_empty()) {
        return Vec::new();
    }
    let Some(title) = t.title.as_deref() else {
        return Vec::new();
    };
    let found = [&MIX_BRACKET_TAIL, &MIX_DASH_TAIL].iter().find_map(|re| {
        let caps = re.as_ref()?.captures(title)?;
        let (whole, phrase) = (caps.get(0)?, tidy(caps.get(1)?.as_str()));
        is_mix_phrase(&phrase).then(|| (whole.start(), phrase))
    });
    let Some((start, phrase)) = found else {
        return Vec::new();
    };
    let Some(new_title) = non_empty(&title[..start]) else {
        return Vec::new();
    };
    change(t, FixField::Title, Some(new_title))
        .into_iter()
        .chain(change(t, FixField::Mix, Some(phrase)))
        .collect()
}

/// Release date ("2019-05-03", "2019") → year, only when the year is empty or 0.
fn year_from_date(t: &FixInput) -> Vec<FieldChange> {
    if t.year.is_some_and(|y| y != 0) {
        return Vec::new();
    }
    let year = t
        .release_date
        .as_deref()
        .and_then(|d| RELEASE_YEAR.as_ref()?.captures(d))
        .and_then(|c| c.get(1)?.as_str().parse::<i64>().ok())
        .filter(|y| (1900..=2100).contains(y));
    year.map(|y| FieldChange {
        field: FixField::Year,
        old: t.year.map(|v| v.to_string()),
        new: Some(y.to_string()),
    })
    .into_iter()
    .collect()
}

/// BPM within 0.02 of a whole number → that number.
fn bpm_round(t: &FixInput) -> Vec<FieldChange> {
    let Some(bpm) = t.bpm.filter(|b| b.is_finite() && *b >= 1.0) else {
        return Vec::new();
    };
    let rounded = bpm.round();
    // Compared in hundredths (BPM is stored with 2 decimals) so 127.98 doesn't fail on float noise.
    let diff = ((bpm * 100.0).round() - rounded * 100.0).abs();
    if diff == 0.0 || diff > 2.0 {
        return Vec::new();
    }
    vec![FieldChange {
        field: FixField::Bpm,
        old: Some(format!("{bpm:.2}")),
        new: Some(format!("{rounded:.2}")),
    }]
}

fn extract_remixer(t: &FixInput) -> Vec<FieldChange> {
    if t.remixer.as_deref().is_some_and(|r| !r.trim().is_empty()) {
        return Vec::new();
    }
    let (Some(title), Some(re)) = (t.title.as_deref(), REMIXER.as_ref()) else {
        return Vec::new();
    };
    re.captures(title)
        .and_then(|c| c.get(1))
        .map(|m| tidy(m.as_str()))
        .filter(|name| {
            !name.is_empty()
                    && !name.eq_ignore_ascii_case("original")
                    // "(Club Edit)" is a mix (ExtractMix), not a remixer called "Club".
                    && !words_all_in(name, MIX_WORDS)
        })
        .and_then(|name| change(t, FixField::Remixer, Some(name)))
        .into_iter()
        .collect()
}

/// "Artist - Title" split on the first spaced dash.
fn split_dash(text: &str) -> Option<(String, String)> {
    let (a, b) = text.split_once(" - ").or_else(|| text.split_once(" – "))?;
    let (a, b) = (tidy(a), tidy(b));
    (!a.is_empty() && !b.is_empty()).then_some((a, b))
}

fn from_filename(t: &FixInput) -> Vec<FieldChange> {
    let missing_title = t.title.as_deref().is_none_or(|v| v.trim().is_empty());
    let missing_artist = t.artist.as_deref().is_none_or(|v| v.trim().is_empty());
    if !(missing_title || missing_artist) {
        return Vec::new();
    }
    let Some((artist, title)) = t.file_stem.as_deref().and_then(split_dash) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if missing_artist {
        out.extend(change(t, FixField::Artist, Some(artist)));
    }
    if missing_title {
        out.extend(change(t, FixField::Title, Some(title)));
    }
    out
}

fn split_title(t: &FixInput) -> Vec<FieldChange> {
    if t.artist.as_deref().is_some_and(|a| !a.trim().is_empty()) {
        return Vec::new();
    }
    let Some((artist, title)) = t.title.as_deref().and_then(split_dash) else {
        return Vec::new();
    };
    change(t, FixField::Title, Some(title))
        .into_iter()
        .chain(change(t, FixField::Artist, Some(artist)))
        .collect()
}

fn bpm_fix(t: &FixInput) -> Vec<FieldChange> {
    let Some(bpm) = t.bpm.filter(|b| *b > 0.0) else {
        return Vec::new();
    };
    let fixed = if bpm < BPM_MIN && bpm * 2.0 <= BPM_MAX {
        bpm * 2.0
    } else if bpm > BPM_MAX && bpm / 2.0 >= BPM_MIN {
        bpm / 2.0
    } else {
        return Vec::new();
    };
    vec![FieldChange {
        field: FixField::Bpm,
        old: Some(format!("{bpm:.2}")),
        new: Some(format!("{fixed:.2}")),
    }]
}

/// "A, A & B" → "A & B": removes repeated names, keeps the first spelling and the separators style.
fn dedupe_artists(v: &str) -> String {
    let parts: Vec<&str> = v
        .split([',', '&'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let mut seen: Vec<String> = Vec::new();
    let mut kept: Vec<&str> = Vec::new();
    for p in &parts {
        let key = p.to_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            kept.push(p);
        }
    }
    if kept.len() == parts.len() {
        return v.to_owned();
    }
    match kept.as_slice() {
        [] => v.to_owned(),
        [one] => (*one).to_owned(),
        [init @ .., last] => format!("{} & {last}", init.join(", ")),
    }
}

/// Tracks each fix would change, in [`ALL_FIXES`] order. `skip(index, fix)` leaves a track out
/// (ignored for that fix). Runs on all cores.
pub fn count_all(
    inputs: &[FixInput],
    skip: impl Fn(usize, FixId) -> bool + Sync,
) -> Vec<(FixId, u32)> {
    let counts: Vec<u32> = inputs
        .par_iter()
        .enumerate()
        .map(|(i, input)| {
            ALL_FIXES
                .iter()
                .map(|&fix| u32::from(!skip(i, fix) && !suggest(fix, input).is_empty()))
                .collect::<Vec<u32>>()
        })
        .reduce(
            || vec![0; ALL_FIXES.len()],
            |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x = x.saturating_add(y);
                }
                a
            },
        );
    ALL_FIXES.iter().copied().zip(counts).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn title(fix: FixId, v: &str) -> Option<String> {
        let input = FixInput {
            title: Some(v.to_owned()),
            artist: Some("Artist".to_owned()),
            ..FixInput::default()
        };
        suggest(fix, &input)
            .into_iter()
            .find(|c| c.field == FixField::Title)
            .and_then(|c| c.new)
    }

    #[test]
    fn patterns_compile() {
        for r in [
            &SPACES,
            &ORIGINAL_MIX,
            &FEAT_IN_TITLE,
            &FEAT_WORD,
            &REMIXER,
            &TRACK_NUMBER,
            &KEY_PREFIX,
            &BPM_PREFIX,
            &KEY_IN_BRACKETS,
            &CATALOG,
            &URL,
            &PROMO,
            &EMPTY_BRACKETS,
            &SQUARE_VERSION,
            &COMMENT_JUNK,
            &HTML_ENTITY,
            &MIX_BRACKET_TAIL,
            &MIX_DASH_TAIL,
            &RELEASE_YEAR,
        ] {
            assert!(r.is_some());
        }
    }

    #[test]
    fn title_fixes() {
        use FixId as F;
        let cases: &[(FixId, &str, Option<&str>)] = &[
            (F::RemoveOriginalMix, "Song (Original Mix)", Some("Song")),
            (F::RemoveOriginalMix, "Song - Original Mix", Some("Song")),
            (F::RemoveTrackNumberPrefix, "01 - Song", Some("Song")),
            (F::RemoveTrackNumberPrefix, "1999", None),
            (F::RemoveKeyBpmPrefix, "1A - 128 - Song", Some("Song")),
            (
                F::RemoveKeyBpmPrefix,
                "8A - 7 - Song (Extended)",
                Some("Song (Extended)"),
            ),
            (F::RemoveKeyBpmPrefix, "Song [11B 124]", Some("Song")),
            (F::RemoveCatalogNumber, "Song [DFTD123]", Some("Song")),
            (
                F::RemoveUrlsJunk,
                "Song (Free Download) www.site.com",
                Some("Song"),
            ),
            (F::RemoveKeyBpmPrefix, "2B Or Not 2B", None),
            (F::RemoveTrackNumberPrefix, "4.20 Blaze", None),
            (F::ReplaceUnderscores, "My_Song", Some("My Song")),
            (F::TrimSymbols, "- Song -", Some("Song")),
            (F::TrimSymbols, "Song...", None),
            (F::FixCasing, "SONG OF THE DJ", Some("Song of the DJ")),
            (F::FixCasing, "DJ", None),
            (F::RemoveEmptyBrackets, "Song ()", Some("Song")),
            (F::UnifyBrackets, "Song [Club Mix]", Some("Song (Club Mix)")),
        ];
        for (fix, input, want) in cases {
            assert_eq!(title(*fix, input).as_deref(), *want, "{fix:?} on {input:?}");
        }
        assert_eq!(repair_mojibake("CafÃ©").as_deref(), Some("Café"));
        assert_eq!(decode_entities("A &amp; B &#39;x&#39;"), "A & B 'x'");
    }

    #[test]
    fn field_fixes() {
        let t = FixInput {
            title: Some("Song (feat. Guest)".into()),
            artist: Some("Main".into()),
            ..FixInput::default()
        };
        let c = suggest(FixId::ExtractFeatFromTitle, &t);
        assert_eq!(c.len(), 2);
        assert_eq!(c[1].new.as_deref(), Some("Main feat. Guest"));
        let t = FixInput {
            title: Some("Song (Joe Remix)".into()),
            ..FixInput::default()
        };
        assert_eq!(
            suggest(FixId::ExtractRemixer, &t)[0].new.as_deref(),
            Some("Joe")
        );
        let t = FixInput {
            file_stem: Some("Main - Song".into()),
            ..FixInput::default()
        };
        assert_eq!(suggest(FixId::ArtistTitleFromFilename, &t).len(), 2);
        let t = FixInput {
            genre: Some("tech-house".into()),
            bpm: Some(64.0),
            artist: Some("A, A & B".into()),
            ..FixInput::default()
        };
        assert_eq!(
            suggest(FixId::GenreNormalize, &t)[0].new.as_deref(),
            Some("Tech House")
        );
        assert_eq!(
            suggest(FixId::BpmHalveDouble, &t)[0].new.as_deref(),
            Some("128.00")
        );
        assert_eq!(
            suggest(FixId::RemoveDupArtists, &t)[0].new.as_deref(),
            Some("A & B")
        );
    }
}

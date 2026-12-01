//! Duplicate detection engine (worded, fielded, tags, contents, audio).
#![forbid(unsafe_code)]

mod exact;
mod keeper;
mod matcher;
mod words;

pub use exact::exact_groups;
pub use keeper::{Criterion, DEFAULT_CRITERIA, Facts, pick_keeper};
pub use matcher::{Item, match_items};
pub use words::{score, tokenize};

use serde::{Deserialize, Serialize};
use specta::Type;

/// Which comparison a scan uses.
#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ScanKind {
    Exact,
    Tags,
    Filename,
    FilenameFields,
    FieldsNoOrder,
}

/// Worded-match options (docs/features/duplicates.md §1/§2).
#[derive(Serialize, Deserialize, Type, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct MatchOptions {
    /// Minimum score, `1..=100`.
    pub threshold: u8,
    pub word_weighting: bool,
    pub match_similar_words: bool,
    /// Pairs whose known durations differ by more than this are not matches.
    pub duration_tolerance_ms: Option<u32>,
}

/// One duplicate group: a reference (keeper candidate) and the items matching it.
#[derive(Serialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    /// Track id (an `f64` so the generated bindings stay plain numbers).
    pub reference: f64,
    /// Members, excluding the reference.
    pub members: Vec<Member>,
}

#[derive(Serialize, Type, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: f64,
    pub score: u8,
}

/// Lowest threshold accepted by [`match_items`]; below it nearly everything matches.
pub const MIN_THRESHOLD: u8 = 50;

/// Why a scan produced no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MatchError {
    #[error("scan cancelled")]
    Cancelled,
    #[error("too many matches; raise the threshold")]
    TooManyMatches,
    #[error("threshold is below the minimum")]
    ThresholdTooLow,
}

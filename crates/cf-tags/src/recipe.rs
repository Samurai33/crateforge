//! Edit recipes (TAG-10): an ordered list of steps run over each selected track — field copy /
//! move / merge / swap / split, prefix / suffix, casing, text presets, number +/-, and actions the
//! storage side carries out (custom-tag ops, mark Incoming, remove from all playlists, date added
//! from the file). Pure: a step reads and writes a [`Record`]; non-field steps come back as
//! [`TrackAction`]s, in step order.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Fields a recipe can read. Text fields can also be written; number fields only take `Number`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RecipeField {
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
    TrackNo,
    DiscNo,
    Bpm,
    Rating,
    Energy,
}

impl RecipeField {
    pub const ALL: [Self; 16] = [
        Self::Title,
        Self::Artist,
        Self::Remixer,
        Self::Album,
        Self::AlbumArtist,
        Self::Label,
        Self::Genre,
        Self::Composer,
        Self::Grouping,
        Self::Comment,
        Self::Year,
        Self::TrackNo,
        Self::DiscNo,
        Self::Bpm,
        Self::Rating,
        Self::Energy,
    ];

    pub fn is_text(self) -> bool {
        (self as usize) < 10
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Valid range and decimals of a number field.
    fn range(self) -> Option<(f64, f64, bool)> {
        match self {
            Self::Year => Some((1000.0, 2999.0, false)),
            Self::TrackNo | Self::DiscNo => Some((1.0, 9999.0, false)),
            Self::Bpm => Some((20.0, 400.0, true)),
            Self::Rating => Some((0.0, 5.0, false)),
            Self::Energy => Some((1.0, 10.0, false)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CaseMode {
    Upper,
    Lower,
    Title,
    Sentence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TextPreset {
    /// Removes `(…)`, `[…]` and `{…}` with what's inside.
    RemoveBrackets,
    RemoveEmoji,
    /// Keeps letters, digits, spaces and common punctuation.
    RemoveSpecialChars,
    /// Drops a trailing audio file extension (`.mp3`, `.flac`…).
    RemoveExtension,
}

/// One step. Ids are custom-tag / category ids (JS numbers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", tag = "op")]
pub enum RecipeStep {
    Copy {
        from: RecipeField,
        to: RecipeField,
    },
    Move {
        from: RecipeField,
        to: RecipeField,
    },
    /// `to` becomes `to + separator + from` (just `from` when `to` is empty).
    Merge {
        from: RecipeField,
        to: RecipeField,
        separator: String,
    },
    Swap {
        a: RecipeField,
        b: RecipeField,
    },
    /// `field` keeps the text before the first `separator`; `into` gets the rest.
    Split {
        field: RecipeField,
        separator: String,
        into: RecipeField,
    },
    Prefix {
        field: RecipeField,
        text: String,
    },
    Suffix {
        field: RecipeField,
        text: String,
    },
    Case {
        field: RecipeField,
        mode: CaseMode,
    },
    Text {
        field: RecipeField,
        preset: TextPreset,
    },
    /// Adds `delta` to a number field, kept inside its valid range; empty values stay empty.
    Number {
        field: RecipeField,
        delta: f64,
    },
    /// `#words` in `field` become custom tags in the category named `category`.
    HashtagTags {
        field: RecipeField,
        category: String,
    },
    ReplaceTag {
        from: f64,
        to: f64,
    },
    /// Removes every custom tag (of one category when given).
    ClearTags {
        category: Option<f64>,
    },
    MarkIncoming {
        on: bool,
    },
    RemoveFromPlaylists,
    DateAddedFromFile,
}

/// What the storage side does for one track, in step order.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackAction {
    AddTags {
        category: String,
        names: Vec<String>,
    },
    ReplaceTag {
        from: f64,
        to: f64,
    },
    ClearTags {
        category: Option<f64>,
    },
    MarkIncoming(bool),
    RemoveFromPlaylists,
    DateAddedFromFile,
}

/// Most steps in one recipe.
pub const MAX_STEPS: usize = 32;
const MAX_TEXT: usize = 200;
/// Values never grow past this (bytes); storage then applies the field's own limit.
const MAX_BUILT: usize = 8 * 1024;
const MAX_HASHTAGS: usize = 32;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RecipeError {
    #[error("{0}")]
    Invalid(&'static str),
}

/// One track's values, indexed like [`RecipeField::ALL`] (numbers as text).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record(pub [Option<String>; 16]);

impl Record {
    pub fn get(&self, f: RecipeField) -> Option<&str> {
        self.0[f.index()].as_deref()
    }
    fn set(&mut self, f: RecipeField, v: Option<String>) {
        self.0[f.index()] = v
            .map(|s| cap(s.trim()).to_owned())
            .filter(|s| !s.is_empty());
    }
}

fn cap(s: &str) -> &str {
    if s.len() <= MAX_BUILT {
        return s;
    }
    let mut end = MAX_BUILT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Checks a recipe before it runs: field kinds, text lengths, step count.
pub fn validate(steps: &[RecipeStep]) -> Result<(), RecipeError> {
    use RecipeStep as S;
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return Err(RecipeError::Invalid("a recipe has 1–32 steps"));
    }
    let text = |f: RecipeField| {
        if f.is_text() {
            Ok(())
        } else {
            Err(RecipeError::Invalid("this step works on text fields only"))
        }
    };
    let short = |s: &str, empty_ok: bool| {
        if s.len() > MAX_TEXT || (!empty_ok && s.is_empty()) {
            Err(RecipeError::Invalid("text in a step is empty or too long"))
        } else {
            Ok(())
        }
    };
    for step in steps {
        match step {
            S::Copy { from, to } | S::Move { from, to } => {
                text(*to)?;
                if from == to {
                    return Err(RecipeError::Invalid("pick two different fields"));
                }
            }
            S::Merge {
                from,
                to,
                separator,
            } => {
                text(*to)?;
                short(separator, true)?;
                if from == to {
                    return Err(RecipeError::Invalid("pick two different fields"));
                }
            }
            S::Swap { a, b } => {
                text(*a)?;
                text(*b)?;
                if a == b {
                    return Err(RecipeError::Invalid("pick two different fields"));
                }
            }
            S::Split {
                field,
                separator,
                into,
            } => {
                text(*field)?;
                text(*into)?;
                short(separator, false)?;
                if field == into {
                    return Err(RecipeError::Invalid("pick two different fields"));
                }
            }
            S::Prefix { field, text: t } | S::Suffix { field, text: t } => {
                text(*field)?;
                short(t, false)?;
            }
            S::Case { field, .. } | S::Text { field, .. } => text(*field)?,
            S::Number { field, delta } => {
                if field.range().is_none() || !delta.is_finite() || delta.abs() > 10_000.0 {
                    return Err(RecipeError::Invalid("pick a number field and an amount"));
                }
            }
            S::HashtagTags { field, category } => {
                text(*field)?;
                short(category.trim(), false)?;
            }
            S::ReplaceTag { from, to } => {
                if (from - to).abs() < 0.5 {
                    return Err(RecipeError::Invalid("pick two different tags"));
                }
            }
            S::ClearTags { .. }
            | S::MarkIncoming { .. }
            | S::RemoveFromPlaylists
            | S::DateAddedFromFile => {}
        }
    }
    Ok(())
}

/// Runs `steps` over one record (already validated). Returns the non-field actions in order.
pub fn run(steps: &[RecipeStep], rec: &mut Record) -> Vec<TrackAction> {
    let mut actions = Vec::new();
    for step in steps {
        if is_action(step) {
            actions.extend(action(step, rec));
        } else {
            field_step(step, rec);
        }
    }
    actions
}

/// Steps the storage side carries out (not field edits).
fn is_action(step: &RecipeStep) -> bool {
    use RecipeStep as S;
    matches!(
        step,
        S::HashtagTags { .. }
            | S::ReplaceTag { .. }
            | S::ClearTags { .. }
            | S::MarkIncoming { .. }
            | S::RemoveFromPlaylists
            | S::DateAddedFromFile
    )
}

/// The action for one track, `None` when there is nothing to do (or it is a field step).
fn action(step: &RecipeStep, rec: &Record) -> Option<TrackAction> {
    use RecipeStep as S;
    match step {
        S::HashtagTags { field, category } => {
            let names = rec.get(*field).map(hashtags).unwrap_or_default();
            (!names.is_empty()).then(|| TrackAction::AddTags {
                category: category.trim().to_owned(),
                names,
            })
        }
        S::ReplaceTag { from, to } => Some(TrackAction::ReplaceTag {
            from: *from,
            to: *to,
        }),
        S::ClearTags { category } => Some(TrackAction::ClearTags {
            category: *category,
        }),
        S::MarkIncoming { on } => Some(TrackAction::MarkIncoming(*on)),
        S::RemoveFromPlaylists => Some(TrackAction::RemoveFromPlaylists),
        S::DateAddedFromFile => Some(TrackAction::DateAddedFromFile),
        _ => None,
    }
}

fn field_step(step: &RecipeStep, rec: &mut Record) {
    use RecipeStep as S;
    {
        match step {
            S::Copy { from, to } => rec.set(*to, rec.get(*from).map(str::to_owned)),
            S::Move { from, to } => {
                let v = rec.get(*from).map(str::to_owned);
                if v.is_some() {
                    rec.set(*to, v);
                    rec.set(*from, None);
                }
            }
            S::Merge {
                from,
                to,
                separator,
            } => {
                if let Some(add) = rec.get(*from).map(str::to_owned) {
                    let next = match rec.get(*to) {
                        Some(cur) => format!("{cur}{separator}{add}"),
                        None => add,
                    };
                    rec.set(*to, Some(next));
                }
            }
            S::Swap { a, b } => {
                let (va, vb) = (
                    rec.get(*a).map(str::to_owned),
                    rec.get(*b).map(str::to_owned),
                );
                rec.set(*a, vb);
                rec.set(*b, va);
            }
            S::Split {
                field,
                separator,
                into,
            } => {
                let parts = rec
                    .get(*field)
                    .and_then(|v| v.split_once(separator.as_str()))
                    .map(|(a, b)| (a.to_owned(), b.to_owned()));
                if let Some((head, tail)) = parts {
                    rec.set(*field, Some(head));
                    rec.set(*into, Some(tail));
                }
            }
            S::Prefix { field, text } => {
                let v = rec.get(*field).map(|v| format!("{text}{v}"));
                if v.is_some() {
                    rec.set(*field, v);
                }
            }
            S::Suffix { field, text } => {
                let v = rec.get(*field).map(|v| format!("{v}{text}"));
                if v.is_some() {
                    rec.set(*field, v);
                }
            }
            S::Case { field, mode } => {
                let v = rec.get(*field).map(|v| case(v, *mode));
                rec.set(*field, v);
            }
            S::Text { field, preset } => {
                let v = rec.get(*field).map(|v| preset_text(v, *preset));
                rec.set(*field, v);
            }
            S::Number { field, delta } => {
                let next = rec
                    .get(*field)
                    .and_then(|v| v.replace(',', ".").parse::<f64>().ok())
                    .zip(field.range())
                    .map(|(n, (lo, hi, decimals))| {
                        let n = (n + delta).clamp(lo, hi);
                        if decimals {
                            format!("{}", (n * 100.0).round() / 100.0)
                        } else {
                            format!("{}", n.round())
                        }
                    });
                if next.is_some() {
                    rec.set(*field, next);
                }
            }
            _ => {}
        }
    }
}

fn case(v: &str, mode: CaseMode) -> String {
    match mode {
        CaseMode::Upper => v.to_uppercase(),
        CaseMode::Lower => v.to_lowercase(),
        CaseMode::Title => crate::fixes::title_case(&v.to_lowercase()),
        CaseMode::Sentence => {
            let lower = v.to_lowercase();
            let mut chars = lower.chars();
            chars
                .next()
                .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
        }
    }
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F | 0x200D | 0x20E3 | 0xE0020..=0xE007F)
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn preset_text(v: &str, preset: TextPreset) -> String {
    match preset {
        TextPreset::RemoveBrackets => {
            let mut out = String::with_capacity(v.len());
            let mut depth = 0usize;
            for c in v.chars() {
                match c {
                    '(' | '[' | '{' => depth += 1,
                    ')' | ']' | '}' if depth > 0 => depth -= 1,
                    _ if depth == 0 => out.push(c),
                    _ => {}
                }
            }
            collapse_spaces(&out)
        }
        TextPreset::RemoveEmoji => {
            collapse_spaces(&v.chars().filter(|c| !is_emoji(*c)).collect::<String>())
        }
        TextPreset::RemoveSpecialChars => collapse_spaces(
            &v.chars()
                .filter(|c| {
                    c.is_alphanumeric() || c.is_whitespace() || "-&'.,()[]!?/:+#\"".contains(*c)
                })
                .collect::<String>(),
        ),
        TextPreset::RemoveExtension => {
            const EXT: &[&str] = &[
                ".mp3", ".flac", ".wav", ".aiff", ".aif", ".m4a", ".aac", ".ogg", ".opus", ".alac",
                ".wma",
            ];
            let lower = v.to_lowercase();
            EXT.iter()
                .find(|e| lower.ends_with(*e))
                .and_then(|e| v.get(..v.len() - e.len()))
                .map_or_else(|| v.to_owned(), |s| s.trim_end().to_owned())
        }
    }
}

/// `#deep #vocal-house` → `["deep", "vocal-house"]` (unique, case-insensitive, at most 32).
fn hashtags(v: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in v.split(|c: char| c.is_whitespace() || c == ',' || c == ';') {
        let Some(tag) = word.strip_prefix('#') else {
            continue;
        };
        let tag: String = tag
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .take(64)
            .collect();
        if !tag.is_empty() && !out.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
            out.push(tag);
            if out.len() == MAX_HASHTAGS {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use RecipeField as F;

    fn rec(pairs: &[(F, &str)]) -> Record {
        let mut r = Record::default();
        for (f, v) in pairs {
            r.0[f.index()] = Some((*v).to_owned());
        }
        r
    }

    #[test]
    fn field_steps() {
        let mut r = rec(&[
            (F::Title, "Song - Extended Mix"),
            (F::Artist, "dj foo"),
            (F::Bpm, "124.5"),
            (F::Comment, "#deep #Deep #vocal-house 🔥"),
        ]);
        let steps = [
            RecipeStep::Split {
                field: F::Title,
                separator: " - ".into(),
                into: F::Grouping,
            },
            RecipeStep::Case {
                field: F::Artist,
                mode: CaseMode::Title,
            },
            RecipeStep::Number {
                field: F::Bpm,
                delta: 300.0,
            },
            RecipeStep::Merge {
                from: F::Grouping,
                to: F::Comment,
                separator: " / ".into(),
            },
            RecipeStep::Text {
                field: F::Comment,
                preset: TextPreset::RemoveEmoji,
            },
            RecipeStep::HashtagTags {
                field: F::Comment,
                category: "Vibe".into(),
            },
            RecipeStep::Swap {
                a: F::Album,
                b: F::Title,
            },
            RecipeStep::MarkIncoming { on: true },
        ];
        assert!(validate(&steps).is_ok());
        let actions = run(&steps, &mut r);
        assert_eq!(r.get(F::Album), Some("Song"));
        assert_eq!(r.get(F::Title), None);
        assert_eq!(r.get(F::Grouping), Some("Extended Mix"));
        assert_eq!(r.get(F::Artist), Some("DJ Foo"));
        assert_eq!(r.get(F::Bpm), Some("400"));
        assert_eq!(
            r.get(F::Comment),
            Some("#deep #Deep #vocal-house / Extended Mix")
        );
        assert_eq!(
            actions,
            vec![
                TrackAction::AddTags {
                    category: "Vibe".into(),
                    names: vec!["deep".into(), "vocal-house".into()]
                },
                TrackAction::MarkIncoming(true),
            ]
        );
    }

    #[test]
    fn presets_and_validation() {
        assert_eq!(
            preset_text("Track (Original Mix) [Label]", TextPreset::RemoveBrackets),
            "Track"
        );
        assert_eq!(
            preset_text("Track.MP3", TextPreset::RemoveExtension),
            "Track"
        );
        assert_eq!(preset_text("A™ ★ B", TextPreset::RemoveSpecialChars), "A B");
        assert_eq!(case("hELLO wORLD", CaseMode::Sentence), "Hello world");
        assert!(
            validate(&[RecipeStep::Copy {
                from: F::Title,
                to: F::Bpm
            }])
            .is_err()
        );
        assert!(validate(&[]).is_err());
    }
}

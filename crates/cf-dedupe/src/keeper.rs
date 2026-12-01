//! Keeper ("reference") selection by ordered criteria (docs/features/duplicates.md §5).

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Serialize, Deserialize, Type, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Criterion {
    InReferenceFolder,
    Lossless,
    Bitrate,
    SampleRate,
    Duration,
    Cues,
    Beatgrid,
    Playlists,
    PlayCount,
    OldestAdded,
    CleanPath,
    NotMissing,
}

/// Spec order; a missing file never wins (DD-08), a reference-folder copy beats everything else.
pub const DEFAULT_CRITERIA: &[Criterion] = &[
    Criterion::NotMissing,
    Criterion::InReferenceFolder,
    Criterion::Lossless,
    Criterion::Bitrate,
    Criterion::SampleRate,
    Criterion::Duration,
    Criterion::Cues,
    Criterion::Beatgrid,
    Criterion::Playlists,
    Criterion::PlayCount,
    Criterion::OldestAdded,
    Criterion::CleanPath,
];

/// What the keeper choice needs to know about one copy.
#[derive(Clone, Debug)]
pub struct Facts {
    pub id: i64,
    pub in_reference: bool,
    pub format: Option<String>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub duration_ms: Option<i64>,
    pub cues: u32,
    pub has_grid: bool,
    pub playlists: u32,
    pub play_count: i64,
    pub date_added: i64,
    pub path: Option<String>,
    pub missing: bool,
}

const LOSSLESS: &[&str] = &["flac", "wav", "wave", "aif", "aiff", "alac"];
const COPY_MARKERS: &[&str] = &["copy", "(1)", "duplicate"];

/// Higher is better.
fn key(f: &Facts, c: Criterion) -> i64 {
    match c {
        Criterion::InReferenceFolder => i64::from(f.in_reference),
        Criterion::Lossless => {
            let fmt = f.format.as_deref().unwrap_or("").to_lowercase();
            if LOSSLESS.contains(&fmt.as_str()) {
                2
            } else {
                i64::from(f.bitrate.unwrap_or(0) >= 256)
            }
        }
        Criterion::Bitrate => f.bitrate.unwrap_or(-1),
        Criterion::SampleRate => f.sample_rate.unwrap_or(-1),
        Criterion::Duration => f.duration_ms.unwrap_or(-1),
        Criterion::Cues => i64::from(f.cues),
        Criterion::Beatgrid => i64::from(f.has_grid),
        Criterion::Playlists => i64::from(f.playlists),
        Criterion::PlayCount => f.play_count,
        Criterion::OldestAdded => f.date_added.saturating_neg(),
        Criterion::CleanPath => {
            let p = f.path.as_deref().unwrap_or("").to_lowercase();
            i64::from(!COPY_MARKERS.iter().any(|m| p.contains(m)))
        }
        Criterion::NotMissing => i64::from(!f.missing),
    }
}

/// Index of the best copy: each criterion keeps only the top scorers, ties fall through to the
/// next criterion, and a final tie keeps the first. `None` for an empty slice.
pub fn pick_keeper(facts: &[Facts], criteria: &[Criterion]) -> Option<usize> {
    let mut alive: Vec<usize> = (0..facts.len()).collect();
    for &c in criteria {
        if alive.len() < 2 {
            break;
        }
        let best = alive
            .iter()
            .filter_map(|&i| facts.get(i))
            .map(|f| key(f, c))
            .max()?;
        alive.retain(|&i| facts.get(i).is_some_and(|f| key(f, c) == best));
    }
    alive.first().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: i64) -> Facts {
        Facts {
            id,
            in_reference: false,
            format: Some("mp3".into()),
            bitrate: Some(320),
            sample_rate: Some(44100),
            duration_ms: Some(1000),
            cues: 0,
            has_grid: false,
            playlists: 0,
            play_count: 0,
            date_added: 10,
            path: Some("/m/a.mp3".into()),
            missing: false,
        }
    }

    #[test]
    fn criteria_order() {
        let mut flac = f(1);
        flac.format = Some("FLAC".into());
        let mut missing_flac = f(2);
        missing_flac.format = Some("flac".into());
        missing_flac.missing = true;
        let mp3 = f(3);
        assert_eq!(
            pick_keeper(&[mp3.clone(), missing_flac, flac], DEFAULT_CRITERIA),
            Some(2)
        );
        assert_eq!(pick_keeper(&[mp3.clone(), f(4)], DEFAULT_CRITERIA), Some(0));
        let mut copy = f(5);
        copy.path = Some("/m/a copy.mp3".into());
        assert_eq!(pick_keeper(&[copy, mp3], DEFAULT_CRITERIA), Some(1));
        assert_eq!(pick_keeper(&[], DEFAULT_CRITERIA), None);
    }
}

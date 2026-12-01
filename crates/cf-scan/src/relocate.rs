//! Relocate (LIB-08): find missing tracks again under a folder the user chose.
//!
//! Matching, most to least certain: same file name and size → same file name, when it's the only
//! candidate. A file is never proposed for two tracks. Partial-hash matching joins when hashes
//! exist (E09). The result is only a proposal; the user reviews it before anything is written.

use std::collections::{HashMap, HashSet};

use cf_db::files::TrackPath;
use rayon::prelude::*;

use crate::{GuardedPath, PathPolicy, remap, walk};

/// Missing-file check (LIB-08): `(track id, missing)` for every track, in parallel. A file counts as
/// present only if its (remapped) path exists **inside an approved folder**, so an unplugged drive
/// or a removed library folder shows as missing rather than being probed.
pub fn check_missing(
    tracks: &[TrackPath],
    policy: &PathPolicy,
    rules: &[remap::RemapRule],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Option<Vec<(i64, bool)>> {
    let flags: Vec<Option<(i64, bool)>> = tracks
        .par_iter()
        .map(|t| {
            if cancelled() {
                return None;
            }
            let path = remap::apply(rules, &t.path);
            let present = policy
                .check(path.as_ref())
                .is_ok_and(|p| p.as_path().is_file());
            Some((t.id, !present))
        })
        .collect();
    flags.into_iter().collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    NameAndSize,
    NameOnly,
}

#[derive(Debug, Clone)]
pub struct Proposal {
    pub track_id: i64,
    /// Stored-path form of the found file.
    pub new_path: String,
    pub confidence: Confidence,
}

/// Walks `root` and proposes a new file for each missing track it can match.
pub fn find(
    missing: &[TrackPath],
    root: &GuardedPath,
    on_progress: impl FnMut(usize),
    keep_going: impl FnMut() -> bool,
) -> Vec<Proposal> {
    let found = walk::find_audio(root, on_progress, keep_going);
    let mut by_name: HashMap<String, Vec<&walk::FoundFile>> = HashMap::new();
    for f in &found {
        if let Some(name) = file_name(&f.key) {
            by_name.entry(name).or_default().push(f);
        }
    }

    let mut used: HashSet<&str> = HashSet::new();
    let mut matched: HashSet<i64> = HashSet::new();
    let mut out = Vec::new();
    // Exact (name + size) matches first, so a name-only guess can't take a file an exact match needs.
    for pass in [Confidence::NameAndSize, Confidence::NameOnly] {
        for track in missing {
            if matched.contains(&track.id) {
                continue;
            }
            let Some(candidates) = file_name(&track.path).and_then(|n| by_name.get(&n)) else {
                continue;
            };
            let free: Vec<&&walk::FoundFile> = candidates
                .iter()
                .filter(|f| !used.contains(f.key.as_str()))
                .collect();
            let pick = match pass {
                Confidence::NameAndSize => {
                    let same: Vec<_> = free
                        .iter()
                        .filter(|f| {
                            track
                                .file_size
                                .is_some_and(|s| u64::try_from(s).ok() == Some(f.size))
                        })
                        .collect();
                    (same.len() == 1).then(|| same[0])
                }
                Confidence::NameOnly => {
                    (candidates.len() == 1 && free.len() == 1).then(|| &free[0])
                }
            };
            if let Some(f) = pick {
                used.insert(f.key.as_str());
                matched.insert(track.id);
                out.push(Proposal {
                    track_id: track.id,
                    new_path: f.key.clone(),
                    confidence: pass,
                });
            }
        }
    }
    out
}

/// Last path component, lowercased (file systems DJs use are mostly case-insensitive).
fn file_name(path: &str) -> Option<String> {
    path.rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .map(str::to_lowercase)
}

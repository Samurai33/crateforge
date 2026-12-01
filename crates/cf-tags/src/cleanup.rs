//! Genre & artist cleanup (FIX-05/06): which distinct values of a field look like spellings of the
//! same thing. Pure: the caller passes the values with their track counts and gets merge
//! suggestions back.
//!
//! Two values belong together when their *fold keys* (lowercase, accents and punctuation removed,
//! `&` = "and") are equal, or close by edit distance — one typo in a key of 6+ characters, two
//! in 12+. Locked values are never merged into something else, but may be a group's target.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use serde::Serialize;
use specta::Type;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// A merge suggestion: `members` (each with its track count) all become `target`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MergeGroup {
    pub target: String,
    /// Every value in the group except `target`, most tracks first.
    pub members: Vec<String>,
    /// Tracks across the whole group (target included).
    pub tracks: u32,
}

/// Values this long are compared with edit distance; above [`MAX_FUZZY`] distinct values only the
/// exact fold-key match runs (keeps a 100k-artist library well under a second).
const MIN_FUZZY_LEN: usize = 6;
const MAX_FUZZY: usize = 60_000;

/// Lowercase, no accents, `&` → "and", only letters and digits.
pub fn fold_key(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.nfkd().filter(|c| !is_combining_mark(*c)) {
        if c == '&' {
            out.push_str("and");
        } else if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// Edit distance (optimal string alignment: a swap of two neighbours is one edit) between `a` and
/// `b` if it is at most `max`, else `None`. Exits early once two consecutive rows exceed `max`
/// (a path can skip at most one row, through a swap).
fn within(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    let mut prev_best = 0;
    for i in 0..a.len() {
        cur[0] = i + 1;
        let mut best = cur[0];
        for j in 0..b.len() {
            let cost = usize::from(a[i] != b[j]);
            let mut d = (prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1);
            if i > 0 && j > 0 && a[i] == b[j - 1] && a[i - 1] == b[j] {
                d = d.min(before[j - 1] + 1);
            }
            cur[j + 1] = d;
            best = best.min(d);
        }
        if best > max && prev_best > max {
            return None;
        }
        prev_best = best;
        std::mem::swap(&mut before, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    let d = prev[b.len()];
    (d <= max).then_some(d)
}

fn allowed_typos(len: usize) -> usize {
    match len {
        0..MIN_FUZZY_LEN => 0,
        MIN_FUZZY_LEN..12 => 1,
        _ => 2,
    }
}

struct Sets(Vec<usize>);

impl Sets {
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[b] = a;
        }
    }
}

/// Merge suggestions over `values` (`(value, tracks)`, distinct). Groups with the most tracks
/// come first. A group whose members are all locked is dropped.
pub fn suggest_merges<S: BuildHasher>(
    values: &[(String, u32)],
    locked: &HashSet<String, S>,
) -> Vec<MergeGroup> {
    let keys: Vec<String> = values.iter().map(|(v, _)| fold_key(v)).collect();
    let mut sets = Sets((0..values.len()).collect());

    // Same fold key.
    let mut by_key: HashMap<&str, usize> = HashMap::new();
    for (i, k) in keys.iter().enumerate() {
        if k.is_empty() {
            continue;
        }
        match by_key.get(k.as_str()) {
            Some(&first) => sets.union(first, i),
            None => {
                by_key.insert(k, i);
            }
        }
    }

    // Close fold keys: compare distinct keys sharing their first two characters, by length.
    if by_key.len() <= MAX_FUZZY {
        let mut buckets: HashMap<String, Vec<(Vec<char>, usize)>> = HashMap::new();
        for (k, &i) in &by_key {
            let chars: Vec<char> = k.chars().collect();
            if chars.len() >= MIN_FUZZY_LEN {
                buckets
                    .entry(chars.iter().take(2).collect())
                    .or_default()
                    .push((chars, i));
            }
        }
        for bucket in buckets.values_mut() {
            bucket.sort_unstable_by_key(|(c, _)| c.len());
            for x in 0..bucket.len() {
                for y in x + 1..bucket.len() {
                    let ((a, ia), (b, ib)) = (&bucket[x], &bucket[y]);
                    let max = allowed_typos(a.len().min(b.len()));
                    if b.len() - a.len() > max.max(2) {
                        break;
                    }
                    if max > 0 && within(a, b, max).is_some() {
                        sets.union(*ia, *ib);
                    }
                }
            }
        }
    }

    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..values.len() {
        let root = sets.find(i);
        groups.entry(root).or_default().push(i);
    }
    let mut out: Vec<MergeGroup> = groups
        .into_values()
        .filter(|g| g.len() > 1)
        .filter_map(|mut g| {
            // Target: a locked value if any, else the most-used one; ties → shorter, then A–Z.
            g.sort_by(|&a, &b| {
                let (va, ca) = &values[a];
                let (vb, cb) = &values[b];
                locked
                    .contains(vb)
                    .cmp(&locked.contains(va))
                    .then(cb.cmp(ca))
                    .then(va.len().cmp(&vb.len()))
                    .then(va.cmp(vb))
            });
            let target = values[g[0]].0.clone();
            let members: Vec<String> = g[1..]
                .iter()
                .map(|&i| values[i].0.clone())
                .filter(|v| !locked.contains(v))
                .collect();
            if members.is_empty() {
                return None;
            }
            let tracks = g
                .iter()
                .map(|&i| values[i].1)
                .fold(0u32, u32::saturating_add);
            Some(MergeGroup {
                target,
                members,
                tracks,
            })
        })
        .collect();
    out.sort_by(|a, b| b.tracks.cmp(&a.tracks).then(a.target.cmp(&b.target)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[(&str, u32)]) -> Vec<(String, u32)> {
        items.iter().map(|(s, n)| ((*s).to_owned(), *n)).collect()
    }

    #[test]
    fn groups_spellings_and_typos() {
        let values = v(&[
            ("Tech House", 140),
            ("Tech-House", 12),
            ("techhouse", 3),
            ("Tehc House", 1),
            ("House", 300),
            ("Drum & Bass", 50),
            ("Drum and Bass", 9),
            ("Dub", 4),
            ("Dubstep", 7),
            ("Beyoncé", 2),
            ("Beyonce", 5),
        ]);
        let groups = suggest_merges(&values, &HashSet::new());
        let find = |t: &str| groups.iter().find(|g| g.target == t);
        let tech = find("Tech House").map(|g| g.members.clone());
        assert_eq!(
            tech,
            Some(vec![
                "Tech-House".into(),
                "techhouse".into(),
                "Tehc House".into()
            ])
        );
        assert_eq!(
            find("Drum & Bass").map(|g| g.members.clone()),
            Some(vec!["Drum and Bass".into()])
        );
        assert!(find("Beyonce").is_some());
        // Short words never fuzzy-match; distinct genres stay apart.
        assert!(
            groups
                .iter()
                .all(|g| g.target != "Dub" && g.target != "House")
        );
        assert_eq!(groups[0].target, "Tech House");
    }

    #[test]
    fn locked_values_are_targets_never_members() {
        let values = v(&[("Techno", 100), ("techno", 2)]);
        let locked: HashSet<String> = ["techno".to_owned()].into();
        let groups = suggest_merges(&values, &locked);
        assert_eq!(groups[0].target, "techno");
        assert_eq!(groups[0].members, vec!["Techno".to_owned()]);
        let both: HashSet<String> = ["techno".to_owned(), "Techno".to_owned()].into();
        assert!(suggest_merges(&values, &both).is_empty());
    }
}

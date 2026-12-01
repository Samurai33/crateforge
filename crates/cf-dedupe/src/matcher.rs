//! Candidate generation (inverted index), pair scoring and dupeGuru-style grouping.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::words::{Dict, score_ids, tokenize};
use crate::{Group, MIN_THRESHOLD, MatchError, MatchOptions, Member, ScanKind};

/// Words appearing in more than this share of items are skipped for candidate generation...
const STOPWORD_DF_DIVISOR: usize = 50; // 2 %
/// ...but only on corpora at least this big.
const STOPWORD_MIN_CORPUS: usize = 200;
const POLL_EVERY: usize = 64;
/// Cancellation poll interval inside one item's candidate loop.
const POLL_COMPARISONS: u32 = 4096;
/// Best matches kept per item.
const MAX_MATCHES_PER_ITEM: usize = 200;
/// Total matches kept across the corpus before the scan gives up.
const MAX_TOTAL_EDGES: usize = 2_000_000;

/// One thing to compare. `fields` meaning depends on [`ScanKind`]:
/// Tags = one entry per selected tag; the filename kinds = `[stem]`.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: i64,
    pub fields: Vec<String>,
    pub duration_ms: Option<i64>,
}

struct Prep {
    id: i64,
    duration_ms: Option<i64>,
    /// Sorted word ids per field.
    fields: Vec<Vec<u32>>,
}

/// Finds duplicate groups among `items` for a worded scan kind.
/// `ScanKind::Exact` is not handled here (see [`crate::exact_groups`]) and yields no groups.
pub fn match_items(
    kind: ScanKind,
    items: &[Item],
    opts: &MatchOptions,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Group>, MatchError> {
    if opts.threshold < MIN_THRESHOLD {
        return Err(MatchError::ThresholdTooLow);
    }
    if kind == ScanKind::Exact || items.len() < 2 {
        return Ok(Vec::new());
    }
    let (preps, dict) = prepare(kind, items);
    let n = preps.len();
    let no_order = kind == ScanKind::FieldsNoOrder;

    let postings = build_postings(&preps, dict.len(), no_order)?;
    let df_cap = if n >= STOPWORD_MIN_CORPUS {
        n / STOPWORD_DF_DIVISOR
    } else {
        usize::MAX
    };

    let stop = AtomicBool::new(false);
    let overflow = AtomicBool::new(false);
    let edges = AtomicUsize::new(0);
    let rows: Vec<Vec<(u32, u8)>> = (0..n)
        .into_par_iter()
        .map_init(
            || vec![0u32; n],
            |stamp, i| {
                if stop.load(Ordering::Relaxed) || (i % POLL_EVERY == 0 && cancelled()) {
                    stop.store(true, Ordering::Relaxed);
                    return Vec::new();
                }
                let a = &preps[i];
                let mark = u32::try_from(i + 1).unwrap_or(u32::MAX);
                let mut out = Vec::new();
                let mut compared = 0u32;
                let fields = if no_order {
                    &a.fields[..]
                } else {
                    &a.fields[..a.fields.len().min(1)]
                };
                for &w in fields.iter().flatten() {
                    let Some(list) = postings.get(w as usize) else {
                        continue;
                    };
                    if list.len() > df_cap {
                        continue;
                    }
                    let start = list.partition_point(|&j| j as usize <= i);
                    for &j in &list[start..] {
                        let slot = &mut stamp[j as usize];
                        if *slot == mark {
                            continue;
                        }
                        *slot = mark;
                        compared += 1;
                        if compared.is_multiple_of(POLL_COMPARISONS)
                            && (stop.load(Ordering::Relaxed) || cancelled())
                        {
                            stop.store(true, Ordering::Relaxed);
                            return Vec::new();
                        }
                        let b = &preps[j as usize];
                        if !duration_ok(a.duration_ms, b.duration_ms, opts) {
                            continue;
                        }
                        let s = pair_score(no_order, &a.fields, &b.fields, &dict, opts);
                        if s >= opts.threshold {
                            out.push((j, s));
                            if out.len() >= 2 * MAX_MATCHES_PER_ITEM {
                                trim(&mut out);
                            }
                        }
                    }
                }
                trim(&mut out);
                if edges.fetch_add(out.len(), Ordering::Relaxed) + out.len() > MAX_TOTAL_EDGES {
                    overflow.store(true, Ordering::Relaxed);
                    stop.store(true, Ordering::Relaxed);
                    return Vec::new();
                }
                out
            },
        )
        .collect();
    if overflow.load(Ordering::Relaxed) {
        return Err(MatchError::TooManyMatches);
    }
    if stop.load(Ordering::Relaxed) || cancelled() {
        return Err(MatchError::Cancelled);
    }
    Ok(build_groups(&preps, &rows))
}

/// Keeps the best `MAX_MATCHES_PER_ITEM` matches (highest score, then lowest index).
fn trim(out: &mut Vec<(u32, u8)>) {
    out.sort_unstable_by_key(|&(j, s)| (std::cmp::Reverse(s), j));
    out.truncate(MAX_MATCHES_PER_ITEM);
}

/// Inverted index: word -> ascending item indexes. Fielded kinds index field 0 only.
fn build_postings(
    preps: &[Prep],
    words: usize,
    no_order: bool,
) -> Result<Vec<Vec<u32>>, MatchError> {
    let mut postings: Vec<Vec<u32>> = vec![Vec::new(); words];
    for (i, p) in preps.iter().enumerate() {
        let idx = u32::try_from(i).map_err(|_| MatchError::TooManyMatches)?;
        let fields = if no_order {
            &p.fields[..]
        } else {
            &p.fields[..p.fields.len().min(1)]
        };
        for &w in fields.iter().flatten() {
            if let Some(list) = postings.get_mut(w as usize)
                && list.last() != Some(&idx)
            {
                list.push(idx);
            }
        }
    }
    Ok(postings)
}

fn prepare(kind: ScanKind, items: &[Item]) -> (Vec<Prep>, Dict) {
    let tokenized: Vec<Vec<Vec<String>>> = items
        .par_iter()
        .map(|it| match kind {
            ScanKind::Tags => it.fields.iter().map(|f| tokenize(f)).collect(),
            ScanKind::Filename => {
                vec![tokenize(&it.fields.join(" "))]
            }
            _ => {
                let stem = it.fields.first().map_or("", String::as_str);
                stem.split('-').map(tokenize).collect()
            }
        })
        .collect();
    let mut dict = Dict::default();
    let preps = items
        .iter()
        .zip(tokenized)
        .map(|(it, fields)| Prep {
            id: it.id,
            duration_ms: it.duration_ms,
            fields: fields.into_iter().map(|f| dict.intern_all(f)).collect(),
        })
        .collect();
    (preps, dict)
}

fn duration_ok(a: Option<i64>, b: Option<i64>, opts: &MatchOptions) -> bool {
    match (opts.duration_tolerance_ms, a, b) {
        (Some(tol), Some(x), Some(y)) => (x - y).abs() <= i64::from(tol),
        _ => true,
    }
}

fn pair_score(no_order: bool, a: &[Vec<u32>], b: &[Vec<u32>], dict: &Dict, o: &MatchOptions) -> u8 {
    if no_order {
        score_no_order(a, b, dict, o)
    } else {
        score_fielded(a, b, dict, o)
    }
}

/// Field i vs field i, minimum; different field counts never match. A field that is
/// empty on both sides is ignored (nothing to compare); all-empty scores 0.
fn score_fielded(a: &[Vec<u32>], b: &[Vec<u32>], dict: &Dict, o: &MatchOptions) -> u8 {
    if a.len() != b.len() {
        return 0;
    }
    let mut min: Option<u8> = None;
    for (fa, fb) in a.iter().zip(b) {
        if fa.is_empty() && fb.is_empty() {
            continue;
        }
        let s = score_ids(fa, fb, dict, o);
        min = Some(min.map_or(s, |m| m.min(s)));
        if s == 0 {
            return 0;
        }
    }
    min.unwrap_or(0)
}

/// Each field of the shorter side takes the best still-unused field of the other; minimum.
fn score_no_order(left: &[Vec<u32>], right: &[Vec<u32>], dict: &Dict, opts: &MatchOptions) -> u8 {
    let (short, long) = if left.len() <= right.len() {
        (left, right)
    } else {
        (right, left)
    };
    let mut used = vec![false; long.len()];
    let mut min: Option<u8> = None;
    for field in short.iter().filter(|f| !f.is_empty()) {
        let mut best: Option<(usize, u8)> = None;
        for (slot, other) in long.iter().enumerate() {
            if used[slot] {
                continue;
            }
            let sc = score_ids(field, other, dict, opts);
            if best.is_none_or(|(_, bs)| sc > bs) {
                best = Some((slot, sc));
            }
        }
        let Some((slot, sc)) = best else { return 0 };
        used[slot] = true;
        min = Some(min.map_or(sc, |m| m.min(sc)));
    }
    min.unwrap_or(0)
}

/// dupeGuru-style grouping: the reference is the item with the most matches (ties: lowest id);
/// a group keeps only still-free items that match the reference itself (not transitive chains).
fn build_groups(preps: &[Prep], rows: &[Vec<(u32, u8)>]) -> Vec<Group> {
    let n = preps.len();
    let mut adj: Vec<Vec<(u32, u8)>> = vec![Vec::new(); n];
    for (i, row) in rows.iter().enumerate() {
        let Ok(iu) = u32::try_from(i) else { continue };
        for &(j, s) in row {
            adj[i].push((j, s));
            adj[j as usize].push((iu, s));
        }
    }
    let mut order: Vec<usize> = (0..n).filter(|&i| !adj[i].is_empty()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(adj[i].len()), preps[i].id));
    let mut taken = vec![false; n];
    let mut groups = Vec::new();
    for r in order {
        if taken[r] {
            continue;
        }
        let mut members: Vec<(i64, u8)> = adj[r]
            .iter()
            .filter(|&&(j, _)| !taken[j as usize])
            .map(|&(j, s)| (preps[j as usize].id, s))
            .collect();
        if members.is_empty() {
            continue;
        }
        taken[r] = true;
        for &(other, _) in &adj[r] {
            taken[other as usize] = true;
        }
        members.sort_by_key(|&(id, s)| (std::cmp::Reverse(s), id));
        #[allow(clippy::cast_precision_loss)] // ids are far below 2^53
        groups.push(Group {
            reference: preps[r].id as f64,
            members: members
                .into_iter()
                .map(|(id, score)| Member {
                    id: id as f64,
                    score,
                })
                .collect(),
        });
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(threshold: u8) -> MatchOptions {
        MatchOptions {
            threshold,
            word_weighting: false,
            match_similar_words: false,
            duration_tolerance_ms: None,
        }
    }

    fn item(id: i64, f: &[&str], d: Option<i64>) -> Item {
        Item {
            id,
            fields: f.iter().map(|s| (*s).to_owned()).collect(),
            duration_ms: d,
        }
    }

    fn never() -> bool {
        false
    }

    #[test]
    fn dolly_parton_is_zero() {
        let items = [
            item(1, &["Dolly Parton - I Will Always Love You"], None),
            item(2, &["Whitney Houston - I Will Always Love You"], None),
        ];
        let g =
            match_items(ScanKind::FilenameFields, &items, &opts(50), &never).unwrap_or_default();
        assert!(g.is_empty());
        let g = match_items(ScanKind::Filename, &items, &opts(60), &never).unwrap_or_default();
        assert_eq!(g.len(), 1); // naive whole-name score is 71
    }

    #[test]
    fn tags_group_with_duration_guard() {
        let items = [
            item(1, &["Daft Punk", "One More Time"], Some(320_000)),
            item(2, &["daft punk", "One More Time!"], Some(321_000)),
            item(3, &["Daft Punk", "One More Time"], Some(200_000)),
        ];
        let mut o = opts(90);
        o.duration_tolerance_ms = Some(3000);
        let g = match_items(ScanKind::Tags, &items, &o, &never).unwrap_or_default();
        assert_eq!(g.len(), 1);
        assert!((g[0].reference - 1.0).abs() < 0.5);
        assert_eq!(
            g[0].members,
            [Member {
                id: 2.0,
                score: 100
            }]
        );
    }

    #[test]
    fn no_order_matches_swapped_fields() {
        let items = [
            item(1, &["Artist One - Song Two"], None),
            item(2, &["Song Two - Artist One"], None),
        ];
        let g = match_items(ScanKind::FieldsNoOrder, &items, &opts(90), &never).unwrap_or_default();
        assert_eq!(g.len(), 1);
        let g =
            match_items(ScanKind::FilenameFields, &items, &opts(90), &never).unwrap_or_default();
        assert!(g.is_empty());
    }

    #[test]
    fn groups_are_not_transitive_and_exclusive() {
        // Chain 1~2, 2~3, 3~4 (1 !~ 3, 2 !~ 4): 2 is the reference (tie on matches, lowest id),
        // takes 1 and 3; 4 only matched 3, which is taken, so it stays out.
        let items = [
            item(1, &["a b"], None),
            item(2, &["b c"], None),
            item(3, &["c d"], None),
            item(4, &["d e"], None),
        ];
        let g = match_items(ScanKind::Filename, &items, &opts(50), &never).unwrap_or_default();
        assert_eq!(g.len(), 1, "{g:?}");
        assert!((g[0].reference - 2.0).abs() < 0.5);
        assert_eq!(g[0].members.len(), 2);
    }

    #[test]
    fn low_threshold_rejected() {
        let items = [item(1, &["a"], None), item(2, &["a"], None)];
        assert_eq!(
            match_items(ScanKind::Filename, &items, &opts(10), &never),
            Err(MatchError::ThresholdTooLow)
        );
    }

    #[test]
    fn cancel() {
        let items = [item(1, &["a b"], None), item(2, &["a b"], None)];
        assert_eq!(
            match_items(ScanKind::Filename, &items, &opts(50), &|| true),
            Err(MatchError::Cancelled)
        );
    }
}

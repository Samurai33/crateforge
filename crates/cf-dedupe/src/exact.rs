//! Exact-content grouping: size, then partial hash, then full hash.

use std::collections::HashMap;

use rayon::prelude::*;

use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Group, MatchError, Member};

type Hash = [u8; 16];

/// Splits `ids` by a key computed in parallel, dropping singletons and items whose key is `None`.
fn split<K>(ids: Vec<i64>, key: &(dyn Fn(i64) -> Option<K> + Sync)) -> Vec<Vec<i64>>
where
    K: std::hash::Hash + Eq + Send,
{
    let keyed: Vec<(K, i64)> = ids
        .into_par_iter()
        .filter_map(|id| key(id).map(|k| (k, id)))
        .collect();
    let mut map: HashMap<K, Vec<i64>> = HashMap::new();
    for (k, id) in keyed {
        map.entry(k).or_default().push(id);
    }
    map.into_values().filter(|v| v.len() > 1).collect()
}

/// Groups byte-identical files. `items` = (id, file size). A `None` hash drops that item.
/// The reference of each group is its lowest id; every member scores 100.
pub fn exact_groups(
    items: &[(i64, u64)],
    partial: &(dyn Fn(i64) -> Option<Hash> + Sync),
    full: &(dyn Fn(i64) -> Option<Hash> + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Vec<Group>, MatchError> {
    let hit = AtomicBool::new(false);
    let guard = |hash: &(dyn Fn(i64) -> Option<Hash> + Sync), id: i64| -> Option<Hash> {
        if hit.load(Ordering::Relaxed) || cancelled() {
            hit.store(true, Ordering::Relaxed);
            return None;
        }
        hash(id)
    };
    let partial_g = |id: i64| guard(partial, id);
    let full_g = |id: i64| guard(full, id);
    let mut by_size: HashMap<u64, Vec<i64>> = HashMap::new();
    for &(id, size) in items {
        by_size.entry(size).or_default().push(id);
    }
    let size_groups: Vec<Vec<i64>> = by_size.into_values().filter(|v| v.len() > 1).collect();
    let mut groups: Vec<Group> = size_groups
        .into_iter()
        .flat_map(|ids| split(ids, &partial_g))
        .flat_map(|ids| split(ids, &full_g))
        .map(|mut ids| {
            ids.sort_unstable();
            #[allow(clippy::cast_precision_loss)] // ids are far below 2^53
            Group {
                reference: ids[0] as f64,
                members: ids[1..]
                    .iter()
                    .map(|&id| Member {
                        id: id as f64,
                        score: 100,
                    })
                    .collect(),
            }
        })
        .collect();
    if hit.load(Ordering::Relaxed) || cancelled() {
        return Err(MatchError::Cancelled);
    }
    groups.sort_by(|a, b| a.reference.total_cmp(&b.reference));
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_partial_full() {
        let items = [(1, 10), (2, 10), (3, 10), (4, 20), (5, 10), (6, 10)];
        let partial = |id: i64| -> Option<Hash> {
            if id == 5 {
                None
            } else {
                Some([u8::from(id == 3); 16])
            }
        };
        let full = |id: i64| -> Option<Hash> { Some([u8::from(id == 6); 16]) };
        let g = exact_groups(&items, &partial, &full, &|| false).unwrap_or_default();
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
}

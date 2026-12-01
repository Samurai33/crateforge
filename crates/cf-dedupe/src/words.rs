//! Tokenizing and multiset word scoring.

use std::collections::HashMap;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::MatchOptions;

const SIMILAR_WORD_RATIO: f64 = 0.8;

/// Lowercase, strip diacritics, drop apostrophes, turn other punctuation into
/// separators and split on whitespace.
pub fn tokenize(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.nfkd().filter(|c| !is_combining_mark(*c)) {
        if matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '`') {
            continue;
        }
        if c.is_alphanumeric() {
            cur.extend(c.to_lowercase());
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Interned words shared by every prepared item.
#[derive(Default)]
pub(crate) struct Dict {
    ids: HashMap<String, u32>,
    words: Vec<String>,
    lens: Vec<u32>,
}

impl Dict {
    pub(crate) fn intern(&mut self, w: String) -> u32 {
        if let Some(&id) = self.ids.get(&w) {
            return id;
        }
        let id = u32::try_from(self.words.len()).unwrap_or(u32::MAX);
        self.lens
            .push(u32::try_from(w.chars().count()).unwrap_or(u32::MAX));
        self.ids.insert(w.clone(), id);
        self.words.push(w);
        id
    }

    /// Interns tokens; the result is sorted (multiset order is irrelevant).
    pub(crate) fn intern_all(&mut self, toks: Vec<String>) -> Vec<u32> {
        let mut v: Vec<u32> = toks.into_iter().map(|t| self.intern(t)).collect();
        v.sort_unstable();
        v
    }

    pub(crate) fn len(&self) -> usize {
        self.words.len()
    }

    fn weight(&self, id: u32, weighted: bool) -> u64 {
        if weighted {
            u64::from(self.lens.get(id as usize).copied().unwrap_or(1))
        } else {
            1
        }
    }

    fn word(&self, id: u32) -> &str {
        self.words.get(id as usize).map_or("", String::as_str)
    }
}

/// Score two sorted id multisets, 0..=100.
pub(crate) fn score_ids(left: &[u32], right: &[u32], dict: &Dict, opts: &MatchOptions) -> u8 {
    let wt = |id: u32| dict.weight(id, opts.word_weighting);
    let total: u64 = left.iter().chain(right).map(|&id| wt(id)).sum();
    if total == 0 {
        return 0;
    }
    let mut matched: u64 = 0;
    let (mut li, mut ri) = (0, 0);
    let (mut rest_l, mut rest_r): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
    while li < left.len() && ri < right.len() {
        match left[li].cmp(&right[ri]) {
            std::cmp::Ordering::Equal => {
                matched += 2 * wt(left[li]);
                li += 1;
                ri += 1;
            }
            std::cmp::Ordering::Less => {
                if opts.match_similar_words {
                    rest_l.push(left[li]);
                }
                li += 1;
            }
            std::cmp::Ordering::Greater => {
                if opts.match_similar_words {
                    rest_r.push(right[ri]);
                }
                ri += 1;
            }
        }
    }
    if opts.match_similar_words {
        rest_l.extend_from_slice(&left[li..]);
        rest_r.extend_from_slice(&right[ri..]);
        let mut used = vec![false; rest_r.len()];
        for &wl in &rest_l {
            let text = dict.word(wl);
            let hit = rest_r.iter().enumerate().position(|(slot, &wr)| {
                !used[slot]
                    && strsim::normalized_levenshtein(text, dict.word(wr)) >= SIMILAR_WORD_RATIO
            });
            if let Some(slot) = hit {
                used[slot] = true;
                matched += wt(wl) + wt(rest_r[slot]);
            }
        }
    }
    round_pct(matched, total)
}

fn round_pct(matched: u64, total: u64) -> u8 {
    let v = (matched * 100 + total / 2) / total;
    u8::try_from(v.min(100)).unwrap_or(100)
}

/// Score two already-tokenized word lists (multiset semantics), 0..=100.
pub fn score(a: &[String], b: &[String], opts: &MatchOptions) -> u8 {
    let mut dict = Dict::default();
    let ia = dict.intern_all(a.to_vec());
    let ib = dict.intern_all(b.to_vec());
    score_ids(&ia, &ib, &dict, opts)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn opts(weighting: bool, similar: bool) -> MatchOptions {
        MatchOptions {
            threshold: 50,
            word_weighting: weighting,
            match_similar_words: similar,
            duration_tolerance_ms: None,
        }
    }

    fn t(s: &str) -> Vec<String> {
        tokenize(s)
    }

    #[test]
    fn tokenizer() {
        assert_eq!(
            t("This guy's song(remix)"),
            ["this", "guys", "song", "remix"]
        );
        assert_eq!(t("Beyoncé – Déjà_vu"), ["beyonce", "deja", "vu"]);
    }

    #[test]
    fn worked_examples() {
        assert_eq!(score(&t("a b c d"), &t("c d e"), &opts(false, false)), 57);
        assert_eq!(
            score(&t("ab cde fghi"), &t("ab cde fghij"), &opts(true, false)),
            53
        );
        assert_eq!(
            score(
                &t("The White Stripes"),
                &t("The White Stripe"),
                &opts(false, true)
            ),
            100
        );
        assert!(
            score(
                &t("The White Stripes"),
                &t("The White Stripe"),
                &opts(false, false)
            ) < 100
        );
        assert_eq!(score(&[], &[], &opts(false, false)), 0);
    }
}

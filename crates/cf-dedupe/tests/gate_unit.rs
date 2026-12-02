//! Release gate step 1: dupeGuru doc examples through the public API.
#![allow(clippy::unwrap_used)]

use cf_dedupe::{Item, MatchOptions, ScanKind, match_items, score, tokenize};

fn opts(threshold: u8, weighting: bool, similar: bool) -> MatchOptions {
    MatchOptions {
        threshold,
        word_weighting: weighting,
        match_similar_words: similar,
        duration_tolerance_ms: None,
    }
}

fn s(a: &str, b: &str, weighting: bool, similar: bool) -> u8 {
    score(&tokenize(a), &tokenize(b), &opts(50, weighting, similar))
}

fn item(id: i64, f: &[&str]) -> Item {
    Item {
        id,
        fields: f.iter().map(|x| (*x).to_owned()).collect(),
        duration_ms: None,
    }
}

#[test]
fn doc_examples_scores() {
    assert_eq!(s("a b c d", "c d e", false, false), 57);
    assert_eq!(s("ab cde fghi", "ab cde fghij", true, false), 53);
    assert_eq!(s("The White Stripes", "The White Stripe", false, true), 100);
    assert_eq!(s("Stripes", "Stripe", false, true), 100);
    assert!(s("Stripes", "Stripe", false, false) < 100);
}

#[test]
fn doc_examples_via_matcher() {
    let never = || false;
    let o = opts(50, false, false);
    // Dolly/Whitney: fields mode compares artist and title separately.
    let fields = [
        item(1, &["Dolly Parton - I Will Always Love You"]),
        item(2, &["Whitney Houston - I Will Always Love You"]),
    ];
    assert!(
        match_items(ScanKind::FilenameFields, &fields, &o, &never)
            .unwrap()
            .is_empty()
    );
    // White Stripes: no-order ignores field order.
    let swapped = [
        item(1, &["The White Stripes - Seven Nation Army"]),
        item(2, &["Seven Nation Army - The White Stripes"]),
    ];
    let g = match_items(
        ScanKind::FieldsNoOrder,
        &swapped,
        &opts(100, false, false),
        &never,
    )
    .unwrap();
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].members[0].score, 100);
    assert!(
        match_items(
            ScanKind::FilenameFields,
            &swapped,
            &opts(100, false, false),
            &never
        )
        .unwrap()
        .is_empty()
    );
}

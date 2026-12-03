//! Release gate step 1 (docs/TESTING.md): `cf-db::query` parser cases and smartlist compile +
//! execution cases against a throwaway library.
#![allow(clippy::unwrap_used)] // tests

use std::path::PathBuf;

use cf_db::{
    Db,
    library::{ListSource, SortSpec, TrackColumn, TrackQuery},
    playlists::ListKind,
    query::{self, QueryTerm},
    rusqlite::{params_from_iter, types::Value},
    smart::{
        Match, SmartField as F, SmartGroup, SmartLimit, SmartNode, SmartOp as O, SmartRule,
        SmartRules,
    },
};

// ---------------------------------------------------------------- fixtures

struct Lib {
    db: Db,
    dir: PathBuf,
}

impl Drop for Lib {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn track(
    path: &str,
    title: &str,
    artist: &str,
    genre: Option<&str>,
    bpm: Option<f64>,
    key: Option<&'static str>,
    rating: Option<i64>,
) -> cf_db::import::NewTrack {
    cf_db::import::NewTrack {
        path: path.to_owned(),
        file_size: 1000,
        file_mtime: 1,
        format: "mp3",
        duration_ms: Some(300_000),
        title: Some(title.to_owned()),
        artist: Some(artist.to_owned()),
        genre: genre.map(str::to_owned),
        bpm,
        key_camelot: key,
        rating,
        year: Some(2001),
        ..Default::default()
    }
}

/// Ids 1..=4: Alpha, Beta, Gamma, Delta (in insert order).
fn lib(name: &str) -> Lib {
    let dir = std::env::temp_dir().join(format!("cf-db-gate-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("lib.db")).unwrap();
    db.upsert_tracks(
        &[
            track(
                "/m/a.mp3",
                "Alpha",
                "Daft Punk",
                Some("House"),
                Some(124.2),
                Some("8A"),
                Some(5),
            ),
            track(
                "/m/b.mp3",
                "Beta",
                "Daft Punk",
                Some("Techno"),
                Some(130.0),
                Some("9A"),
                Some(3),
            ),
            track(
                "/m/c.mp3",
                "Gamma",
                "Other",
                Some("House"),
                Some(126.0),
                Some("8B"),
                Some(4),
            ),
            track("/m/d.mp3", "Delta", "Foo", None, None, None, None),
        ],
        1_000,
    )
    .unwrap();
    let cat = db.create_category("Vibe", None).unwrap();
    let vocal = db.create_tag(cat, "vocal").unwrap();
    let dark = db.create_tag(cat, "dark").unwrap();
    db.set_tag(&[1, 3], vocal, true, 2_000).unwrap();
    db.set_tag(&[1, 2], dark, true, 2_000).unwrap();
    Lib { db, dir }
}

fn search_ids(lib: &Lib, q: &str) -> Vec<i64> {
    let f = query::parse(q);
    let sql = format!(
        "SELECT t.id FROM track t {} ORDER BY t.id",
        f.where_clause()
    );
    lib.db
        .read(|c| {
            let mut st = c.prepare(&sql)?;
            let rows = st.query_map(params_from_iter(f.params.iter()), |r| r.get(0))?;
            Ok(rows.collect::<Result<Vec<i64>, _>>()?)
        })
        .unwrap()
}

// ---------------------------------------------------------------- query parser

fn sql(q: &str) -> (String, Vec<Value>) {
    let f = query::parse(q);
    (f.where_clause(), f.params)
}

const LIVE_ONLY: &str = "WHERE t.date_archived IS NULL";

#[test]
fn empty_and_degenerate_input_filters_only_archived() {
    for q in [
        "", "   ", "\t\n", "-", "--", "\"\"", ":", "::", "a:", "bpm:",
    ] {
        let (w, p) = sql(q);
        assert!(w.ends_with("t.date_archived IS NULL"), "{q:?} -> {w}");
        assert_eq!(w.matches('?').count(), p.len(), "{q:?}");
    }
    assert_eq!(sql("  ").0, LIVE_ONLY);
}

#[test]
fn numeric_comparisons_and_ranges() {
    assert_eq!(
        sql("bpm>120"),
        (
            "WHERE t.bpm > ? AND t.date_archived IS NULL".to_owned(),
            vec![Value::Real(120.0)]
        )
    );
    for (q, op) in [("bpm>=120", ">="), ("bpm<=120", "<="), ("bpm<120", "<")] {
        assert!(sql(q).0.contains(&format!("t.bpm {op} ?")), "{q}");
    }
    // Whole BPM = "this tempo".
    assert!(sql("bpm:124").0.contains("round(t.bpm) = ?"));
    // Range with decimals (comma or dot).
    let (w, p) = sql("bpm:120.5-128.5");
    assert!(w.contains("t.bpm BETWEEN ? AND ?"));
    assert_eq!(p, vec![Value::Real(120.5), Value::Real(128.5)]);
    assert!(sql("year:2000-2010").0.contains("t.year BETWEEN ? AND ?"));
    assert!(sql("rating>=4").0.contains("t.rating >= ?"));
    assert!(sql("time:3:00-5:00").0.contains("BETWEEN"));
    // Comparison on a text field is plain free text, not a condition on the column.
    assert!(sql("artist>x").0.contains("track_fts"));
}

#[test]
fn key_values_all_notations_and_lists() {
    assert_eq!(sql("key:8A").1, vec![Value::Text("8A".into())]);
    // Musical spelling resolves to Camelot.
    assert_eq!(sql("key:Am").1, vec![Value::Text("8A".into())]);
    assert_eq!(sql("key:8A,9A").1.len(), 2);
    assert!(sql("key:8A,9A").0.contains(" OR "));
    // Unknown key: the term degrades to free text (no condition on the key column).
    assert!(!sql("key:H#").0.contains("key_camelot"));
}

#[test]
fn text_fields_phrases_and_negation() {
    assert_eq!(sql("artist:daft").1, vec![Value::Text("%daft%".into())]);
    assert_eq!(
        sql("artist:\"daft punk\"").1,
        vec![Value::Text("%daft punk%".into())]
    );
    assert!(sql("-artist:daft").0.contains("NOT (t.artist LIKE ?"));
    assert!(sql("format:mp3").0.contains("t.format = ? COLLATE NOCASE"));
    // A quoted phrase is free text, never a field even when it looks like one.
    let (w, p) = sql("\"artist:daft\"");
    assert!(w.contains("track_fts") && !w.contains("t.artist"));
    assert_eq!(p, vec![Value::Text("\"artist daft\"".into())]); // FTS-sanitized
    // Negated free text.
    assert!(
        sql("-house")
            .0
            .contains("NOT IN (SELECT rowid FROM track_fts")
    );
    // Several free words go into ONE match expression.
    assert_eq!(sql("a b c").1.len(), 1);
    // `OR` is a plain word: this syntax has no OR operator (alternatives use commas).
    assert_eq!(
        sql("a OR b").1,
        vec![Value::Text("\"a\"* \"OR\"* \"b\"*".into())]
    );
}

#[test]
fn flags_tags_and_archived_default() {
    assert!(sql("is:missing").0.contains("t.missing = 1"));
    assert!(sql("has:cues").0.contains("FROM cue"));
    assert!(sql("no:cues").0.contains("NOT (EXISTS"));
    assert!(sql("is:incoming").0.contains("t.incoming = 1"));
    assert!(sql("is:color").0.contains("t.color IS NOT NULL"));
    // Archived tracks only when asked.
    assert!(sql("is:archived").0.contains("t.date_archived IS NOT NULL"));
    assert!(!sql("is:archived").0.ends_with("t.date_archived IS NULL"));
    assert!(sql("tag:vocal").0.contains("track_tag"));
    assert_eq!(sql("tag:vocal").1, vec![Value::Text("vocal".into())]);
    assert!(sql("check:corrupt").0.contains("track_check"));
    assert!(!sql("check:bogus").0.contains("track_check"));
    assert!(sql("locked:bpm").0.contains("field_meta"));
}

#[test]
fn malformed_input_never_panics() {
    let nasty = [
        "\"unterminated phrase",
        "artist:\"unterminated",
        "bpm:--5",
        "bpm:5-",
        "bpm:-",
        "bpm:1-2-3",
        "bpm:inf",
        "bpm:NaN",
        "bpm:1e999",
        "bpm>=",
        ">=",
        "<>",
        "key:,,,",
        "tag:,",
        "tag:\"",
        "artist:%_\\",
        "NEAR(a b) OR AND NOT * ^ ( ) { }",
        "é ü 日本語 🎵 artist:日本",
        "a\0b",
        "-\"quoted negation\"",
        "time:99:99:99",
        "archived:2021-13-45",
        "archived:2021-01-01..",
        "key:8A,H#",
        "bpm:120,abc",
    ];
    for q in nasty {
        let f = query::parse(q);
        assert_eq!(
            f.where_clause().matches('?').count(),
            f.params.len(),
            "placeholder mismatch for {q:?}"
        );
        let _ = query::query_explain(q);
    }
    // Huge input is bounded by the term cap (16 terms), not by its length.
    let many = (0..500)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    assert_eq!(query::parse(&many).params.len(), 1);
    let many_fields = (0..100).map(|_| "artist:x").collect::<Vec<_>>().join(" ");
    assert_eq!(query::parse(&many_fields).params.len(), 16);
}

#[test]
fn query_explain_reports_terms_with_offsets() {
    let q = "artist:daft -key:8A \"deep house\" bpm:abc";
    let terms = query::query_explain(q);
    let raws: Vec<&str> = terms.iter().map(|t| t.raw.as_str()).collect();
    assert_eq!(
        raws,
        ["artist:daft", "-key:8A", "\"deep house\"", "bpm:abc"]
    );
    let by = |i: usize| -> &QueryTerm { &terms[i] };
    assert_eq!(by(0).field.as_deref(), Some("artist"));
    assert!(!by(0).negated && !by(0).free_text);
    assert!(by(1).negated && by(1).field.as_deref() == Some("key"));
    assert!(by(2).free_text && by(2).field.is_none());
    // An unparseable value degrades to free text.
    assert!(by(3).free_text);
    for t in &terms {
        assert_eq!(&q[t.start as usize..t.end as usize], t.raw);
    }
}

#[test]
fn queries_return_the_right_rows() {
    let l = lib("query");
    assert_eq!(search_ids(&l, ""), [1, 2, 3, 4]);
    assert_eq!(search_ids(&l, "daft"), [1, 2]);
    assert_eq!(search_ids(&l, "\"daft punk\""), [1, 2]);
    assert_eq!(search_ids(&l, "artist:daft bpm:120-128"), [1]);
    assert_eq!(search_ids(&l, "bpm>125"), [2, 3]);
    assert_eq!(search_ids(&l, "bpm<=124.2"), [1]);
    assert_eq!(search_ids(&l, "bpm:124"), [1]);
    assert_eq!(search_ids(&l, "key:8A"), [1]);
    assert_eq!(search_ids(&l, "key:8A,8B"), [1, 3]);
    assert_eq!(search_ids(&l, "genre:house -artist:daft"), [3]);
    assert_eq!(search_ids(&l, "tag:vocal"), [1, 3]);
    assert_eq!(search_ids(&l, "tag:vocal,dark"), [1, 2, 3]);
    assert_eq!(search_ids(&l, "-tag:vocal"), [2, 4]);
    assert_eq!(search_ids(&l, "tag:vocal tag:dark"), [1]);
    assert_eq!(search_ids(&l, "rating>=4"), [1, 3]);
    assert_eq!(search_ids(&l, "alp"), [1]); // prefix
    assert_eq!(search_ids(&l, "-alpha"), [2, 3, 4]);
    assert_eq!(search_ids(&l, "no:art"), [1, 2, 3, 4]);
    assert_eq!(search_ids(&l, "is:missing"), Vec::<i64>::new());
    // Hostile text stays data.
    assert_eq!(
        search_ids(&l, "artist:x'); DROP TABLE track;--"),
        Vec::<i64>::new()
    );
    assert_eq!(search_ids(&l, ""), [1, 2, 3, 4]);
}

// ---------------------------------------------------------------- smartlists

fn rule(field: F, op: O, values: &[&str]) -> SmartNode {
    SmartNode::Rule(SmartRule {
        field,
        op,
        values: values.iter().map(|v| (*v).to_owned()).collect(),
    })
}

fn group(matching: Match, rules: Vec<SmartNode>) -> SmartNode {
    SmartNode::Group(SmartGroup { matching, rules })
}

fn rules(matching: Match, nodes: Vec<SmartNode>) -> SmartRules {
    SmartRules {
        matching,
        rules: nodes,
        limit: None,
    }
}

fn one(field: F, op: O, values: &[&str]) -> SmartRules {
    rules(Match::All, vec![rule(field, op, values)])
}

/// Saves a smartlist and returns the ids of its tracks.
fn smart_ids(l: &Lib, r: &SmartRules) -> Vec<i64> {
    let id = l.db.save_smart(None, None, "S", r, 3_000).unwrap();
    list_ids(l, id)
}

#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)] // small test ids
fn list_ids(l: &Lib, id: i64) -> Vec<i64> {
    let page =
        l.db.track_page(&TrackQuery {
            offset: 0,
            limit: 100,
            sort: vec![SortSpec {
                column: TrackColumn::Title,
                descending: false,
            }],
            search: None,
            source: ListSource::List { id: id as f64 },
        })
        .unwrap();
    let mut ids: Vec<i64> = page.rows.iter().map(|r| r.id as i64).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn text_rules_execute() {
    let l = lib("smart-text");
    let t = |op, v: &str| smart_ids(&l, &one(F::Title, op, &[v]));
    assert_eq!(t(O::Contains, "ET"), [2]);
    assert_eq!(t(O::NotContains, "a"), Vec::<i64>::new()); // every title has an a
    assert_eq!(t(O::Is, "alpha"), [1]);
    assert_eq!(t(O::IsNot, "alpha"), [2, 3, 4]);
    assert_eq!(t(O::StartsWith, "ga"), [3]);
    assert_eq!(t(O::EndsWith, "ta"), [2, 4]);
    assert_eq!(t(O::Matches, "^(alpha|delta)$"), [1, 4]);
    assert_eq!(smart_ids(&l, &one(F::Genre, O::IsEmpty, &[])), [4]);
    assert_eq!(smart_ids(&l, &one(F::Genre, O::IsNotEmpty, &[])), [1, 2, 3]);
    // LIKE wildcards in values are literal.
    assert_eq!(t(O::Contains, "%"), Vec::<i64>::new());
    assert_eq!(smart_ids(&l, &one(F::FileName, O::Is, &["c.mp3"])), [3]);
    assert_eq!(
        smart_ids(&l, &one(F::Location, O::StartsWith, &["/m/"])),
        [1, 2, 3, 4]
    );
}

#[test]
fn number_rules_execute() {
    let l = lib("smart-num");
    let n = |op, v: &[&str]| smart_ids(&l, &one(F::Bpm, op, v));
    assert_eq!(n(O::Eq, &["130"]), [2]);
    assert_eq!(n(O::Ne, &["130"]), [1, 3, 4]); // NULL counts as "not 130"
    assert_eq!(n(O::Lt, &["126"]), [1]);
    assert_eq!(n(O::Le, &["126"]), [1, 3]);
    assert_eq!(n(O::Gt, &["126"]), [2]);
    assert_eq!(n(O::Ge, &["126"]), [2, 3]);
    assert_eq!(n(O::Between, &["130", "125"]), [2, 3]); // bounds in any order
    assert_eq!(n(O::IsEmpty, &[]), [4]);
    assert_eq!(smart_ids(&l, &one(F::Rating, O::Ge, &["4"])), [1, 3]);
}

#[test]
fn key_color_flag_tag_and_date_rules_execute() {
    let l = lib("smart-misc");
    assert_eq!(smart_ids(&l, &one(F::Key, O::Is, &["8A"])), [1]);
    assert_eq!(smart_ids(&l, &one(F::Key, O::Is, &["Am"])), [1]);
    assert_eq!(smart_ids(&l, &one(F::Key, O::IsNot, &["8A"])), [2, 3, 4]);
    // 8A is compatible with 8A, 7A, 9A and 8B.
    assert_eq!(
        smart_ids(&l, &one(F::Key, O::CompatibleWith, &["8A"])),
        [1, 2, 3]
    );
    assert_eq!(
        smart_ids(&l, &one(F::Missing, O::IsTrue, &[])),
        Vec::<i64>::new()
    );
    assert_eq!(
        smart_ids(&l, &one(F::Missing, O::IsFalse, &[])),
        [1, 2, 3, 4]
    );
    assert_eq!(
        smart_ids(&l, &one(F::HasArt, O::IsFalse, &[])),
        [1, 2, 3, 4]
    );
    assert_eq!(smart_ids(&l, &one(F::Color, O::IsEmpty, &[])), [1, 2, 3, 4]);
    // Tags: 1 = vocal (tracks 1, 3), 2 = dark (tracks 1, 2).
    assert_eq!(
        smart_ids(&l, &one(F::Tag, O::HasAny, &["1", "2"])),
        [1, 2, 3]
    );
    assert_eq!(smart_ids(&l, &one(F::Tag, O::HasAll, &["1", "2"])), [1]);
    assert_eq!(smart_ids(&l, &one(F::Tag, O::HasNone, &["1"])), [2, 4]);
    // Everything was added at 1 000 ms, i.e. long ago.
    assert_eq!(
        smart_ids(&l, &one(F::DateAdded, O::InLastDays, &["7"])),
        Vec::<i64>::new()
    );
    assert_eq!(
        smart_ids(&l, &one(F::DateAdded, O::NotInLastDays, &["7"])),
        [1, 2, 3, 4]
    );
    assert_eq!(
        smart_ids(&l, &one(F::DateAdded, O::ThisYear, &[])),
        Vec::<i64>::new()
    );
    assert_eq!(
        smart_ids(&l, &one(F::DateArchived, O::IsEmpty, &[])),
        [1, 2, 3, 4]
    );
}

#[test]
fn search_field_uses_the_query_syntax() {
    let l = lib("smart-search");
    assert_eq!(
        smart_ids(&l, &one(F::Search, O::Matches, &["bpm:120-128 tag:vocal"])),
        [1, 3]
    );
    assert_eq!(
        smart_ids(&l, &one(F::Search, O::Matches, &["artist:daft -key:9A"])),
        [1]
    );
}

#[test]
fn nested_groups_and_or() {
    let l = lib("smart-groups");
    // house AND (bpm > 125 OR rating = 5)
    let r = rules(
        Match::All,
        vec![
            rule(F::Genre, O::Is, &["house"]),
            group(
                Match::Any,
                vec![
                    rule(F::Bpm, O::Gt, &["125"]),
                    rule(F::Rating, O::Eq, &["5"]),
                ],
            ),
        ],
    );
    assert_eq!(smart_ids(&l, &r), [1, 3]);
    // techno OR (house AND rating >= 5)
    let r = rules(
        Match::Any,
        vec![
            rule(F::Genre, O::Is, &["techno"]),
            group(
                Match::All,
                vec![
                    rule(F::Genre, O::Is, &["house"]),
                    rule(F::Rating, O::Ge, &["5"]),
                ],
            ),
        ],
    );
    assert_eq!(smart_ids(&l, &r), [1, 2]);
    // A smartlist without rules is empty, not the whole library.
    assert_eq!(smart_ids(&l, &rules(Match::All, vec![])), Vec::<i64>::new());
}

#[test]
fn limit_and_sort() {
    let l = lib("smart-limit");
    let mut r = one(F::Bpm, O::IsNotEmpty, &[]);
    r.limit = Some(SmartLimit {
        count: 2,
        by: TrackColumn::Bpm,
        descending: true,
    });
    assert_eq!(smart_ids(&l, &r), [2, 3]); // the two fastest
    r.limit = Some(SmartLimit {
        count: 1,
        by: TrackColumn::Rating,
        descending: false,
    });
    assert_eq!(smart_ids(&l, &r), [2]); // lowest rating among those with a BPM
    for bad in [0, 100_001] {
        r.limit = Some(SmartLimit {
            count: bad,
            by: TrackColumn::Bpm,
            descending: false,
        });
        assert!(l.db.save_smart(None, None, "bad", &r, 3_000).is_err());
    }
}

#[test]
fn playlist_references_and_cycles() {
    let l = lib("smart-refs");
    let pl =
        l.db.create_playlist_with(None, "P", &[2, 3], 3_000)
            .unwrap();
    let s = |id: i64| id.to_string();

    assert_eq!(smart_ids(&l, &one(F::Playlist, O::In, &[&s(pl)])), [2, 3]);
    assert_eq!(
        smart_ids(&l, &one(F::Playlist, O::NotIn, &[&s(pl)])),
        [1, 4]
    );
    // The same list twice, and a list that doesn't exist, add nothing.
    assert_eq!(
        smart_ids(&l, &one(F::Playlist, O::In, &[&s(pl), &s(pl), "9999"])),
        [2, 3]
    );
    assert_eq!(
        smart_ids(&l, &one(F::Playlist, O::In, &["9999"])),
        Vec::<i64>::new()
    );

    // A folder counts the tracks of its playlists.
    let folder =
        l.db.create_list(None, "F", ListKind::Folder, 3_000)
            .unwrap();
    l.db.create_playlist_with(Some(folder), "I", &[1], 3_000)
        .unwrap();
    assert_eq!(smart_ids(&l, &one(F::Playlist, O::In, &[&s(folder)])), [1]);

    // A smartlist referring to another smartlist expands it.
    let base =
        l.db.save_smart(None, None, "Base", &one(F::Genre, O::Is, &["house"]), 3_000)
            .unwrap();
    let derived = rules(
        Match::All,
        vec![
            rule(F::Playlist, O::In, &[&s(base)]),
            rule(F::Rating, O::Ge, &["5"]),
        ],
    );
    assert_eq!(smart_ids(&l, &derived), [1]);

    // Cycles: self reference, A -> B -> A, and the editor preview.
    let a = l.db.create_list(None, "A", ListKind::Smart, 3_000).unwrap();
    let b =
        l.db.save_smart(None, None, "B", &one(F::Playlist, O::In, &[&s(a)]), 3_000)
            .unwrap();
    assert!(
        l.db.set_list_rules(a, &one(F::Playlist, O::In, &[&s(a)]), 3_100)
            .is_err()
    );
    assert!(
        l.db.set_list_rules(a, &one(F::Playlist, O::In, &[&s(b)]), 3_100)
            .is_err()
    );
    assert!(
        l.db.count_rules(Some(a), &one(F::Playlist, O::In, &[&s(b)]))
            .is_err()
    );
    // A can still be saved with harmless rules afterwards, and B follows.
    l.db.set_list_rules(a, &one(F::Genre, O::Is, &["techno"]), 3_200)
        .unwrap();
    assert_eq!(list_ids(&l, b), [2]);
}

#[test]
fn count_rules_preview_matches_execution() {
    let l = lib("smart-count");
    assert_eq!(
        l.db.count_rules(None, &one(F::Genre, O::Is, &["house"]))
            .unwrap(),
        2
    );
    assert_eq!(
        l.db.count_rules(None, &rules(Match::All, vec![])).unwrap(),
        0
    );
}

#[test]
fn bad_shapes_are_rejected_not_panicked() {
    let l = lib("smart-bad");
    let bad = |r: &SmartRules| l.db.save_smart(None, None, "x", r, 1).is_err();
    // Operator that doesn't fit the field.
    assert!(bad(&one(F::Bpm, O::Contains, &["1"])));
    assert!(bad(&one(F::Title, O::Gt, &["1"])));
    assert!(bad(&one(F::Tag, O::Is, &["1"])));
    assert!(bad(&one(F::Missing, O::Contains, &[])));
    // Missing / unparsable values.
    assert!(bad(&one(F::Bpm, O::Eq, &[])));
    assert!(bad(&one(F::Bpm, O::Between, &["1"])));
    assert!(bad(&one(F::Bpm, O::Eq, &["abc"])));
    assert!(bad(&one(F::Key, O::Is, &["H#"])));
    assert!(bad(&one(F::Color, O::Is, &["not-a-color"])));
    assert!(bad(&one(F::DateAdded, O::InLastDays, &["-1"])));
    assert!(bad(&one(F::DateAdded, O::InLastDays, &["99999"])));
    assert!(bad(&one(F::Title, O::Matches, &["("])));
    assert!(bad(&one(F::Playlist, O::In, &["abc"])));
    // Too many values / too long a value.
    let many: Vec<String> = (0..5_000).map(|i| i.to_string()).collect();
    let refs: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(bad(&one(F::Tag, O::HasAny, &refs)));
    let long = "x".repeat(100_000);
    assert!(bad(&one(F::Title, O::Contains, &[&long])));
    // Injection text is data.
    assert_eq!(
        smart_ids(
            &l,
            &one(F::Title, O::Contains, &["'); DROP TABLE track;--"])
        ),
        Vec::<i64>::new()
    );
    assert_eq!(search_ids(&l, ""), [1, 2, 3, 4]);
    // Nesting depth is capped.
    let mut deep = rule(F::Title, O::IsEmpty, &[]);
    for _ in 0..20 {
        deep = group(Match::All, vec![deep]);
    }
    assert!(bad(&rules(Match::All, vec![deep])));
}

#[test]
fn every_field_op_pair_compiles_with_plausible_values() {
    let l = lib("smart-matrix");
    let infos = cf_db::smart::fields();
    for info in &infos {
        for op in &info.ops {
            let values: &[&str] = match (info.field, op) {
                (
                    _,
                    O::IsEmpty
                    | O::IsNotEmpty
                    | O::IsTrue
                    | O::IsFalse
                    | O::ThisWeek
                    | O::ThisMonth
                    | O::ThisYear,
                ) => &[],
                (_, O::Between) => &["1", "2"],
                (_, O::InLastDays | O::NotInLastDays) => &["7"],
                (F::Key, _) => &["8A"],
                (F::Color, _) => &["red"],
                (F::Tag | F::Playlist, _) => &["1"],
                (F::Search, _) => &["bpm:120-128"],
                _ if info.ops.contains(&O::Eq) => &["5"],
                _ => &["a"],
            };
            let r = one(info.field, *op, values);
            let n = l.db.count_rules(None, &r);
            assert!(n.is_ok(), "{:?} {:?} failed: {n:?}", info.field, op);
        }
    }
}

//! Dev benchmark for `Db::track_page` on 100k synthetic tracks (never shipped).
//!
//! `cargo run -p cf-db --example page_bench --release`

// A benchmark prints its table and may unwrap; it is not part of the app.
#![allow(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::too_many_lines, clippy::similar_names)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]

use std::time::Instant;

use cf_db::{
    Db,
    library::{ListSource, SortSpec, TrackColumn, TrackQuery},
    rusqlite::params,
};

use TrackColumn as C;

const N: i64 = 100_000;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const WORDS: &[&str] = &[
    "Midnight", "Groove", "Echo", "Neon", "Deep", "Solar", "Velvet", "Pulse", "Chrome", "Ocean",
    "Dust", "Fire", "Ghost", "Rider", "Dream", "Skyline", "Funk", "Drift", "Static", "Bloom",
    "Lunar", "Atlas", "Rhythm", "Shadow", "Tide", "Wire", "Amber", "Zero", "Heat", "Noir",
];
const GENRES: &[&str] = &[
    "House",
    "Deep House",
    "Techno",
    "Drum & Bass",
    "Disco",
    "Hip Hop",
    "Trance",
    "Ambient",
    "Funk",
    "Garage",
    "Breaks",
    "Electro",
    "Pop",
    "Reggae",
    "Soul",
    "Jazz",
];
const KEYS: &[&str] = &[
    "1A", "2A", "3A", "4A", "5A", "6A", "7A", "8A", "9A", "10A", "11A", "12A", "1B", "2B", "3B",
    "4B", "5B", "6B", "7B", "8B", "9B", "10B", "11B", "12B",
];
const FORMATS: &[&str] = &["mp3", "flac", "wav", "m4a", "aiff"];

fn phrase(r: &mut Rng, n: u64) -> String {
    (0..=r.below(n))
        .map(|_| WORDS[r.below(WORDS.len() as u64) as usize])
        .collect::<Vec<_>>()
        .join(" ")
}

fn build(db: &Db) {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    db.write(|tx| {
        let mut st = tx
            .prepare(
                "INSERT INTO track (path, path_lc, title, artist, album, label, genre, bpm,
                   key_camelot, duration_ms, bitrate, year, rating, format, date_added,
                   date_modified, missing, date_archived, play_count, last_played, energy,
                   file_size, comment)
                 VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14, ?15,
                   ?16, ?17, ?18, ?19, ?20, ?21)",
            )
            .unwrap();
        for i in 0..N {
            let path = format!("/music/{}/{}/{i}.mp3", phrase(&mut r, 1), phrase(&mut r, 1));
            let archived: Option<i64> = (r.below(20) == 0).then_some(1_700_000_000_000);
            let bpm: Option<f64> = (r.below(10) != 0).then(|| 80.0 + r.below(9000) as f64 / 100.0);
            let played: Option<i64> =
                (r.below(3) == 0).then(|| 1_600_000_000_000 + r.below(100_000_000_000) as i64);
            st.execute(params![
                path,
                phrase(&mut r, 4),
                phrase(&mut r, 2),
                phrase(&mut r, 3),
                phrase(&mut r, 1),
                GENRES[r.below(GENRES.len() as u64) as usize],
                bpm,
                KEYS[r.below(KEYS.len() as u64) as usize],
                120_000 + r.below(400_000) as i64,
                [128, 192, 256, 320, 1411][r.below(5) as usize],
                1990 + r.below(35) as i64,
                r.below(6) as i64,
                FORMATS[r.below(5) as usize],
                1_500_000_000_000 + r.below(200_000_000_000) as i64,
                i64::from(r.below(50) == 0),
                archived,
                r.below(30) as i64,
                played,
                1 + r.below(10) as i64,
                1_000_000 + r.below(20_000_000) as i64,
                phrase(&mut r, 6),
            ])
            .unwrap();
        }
        tx.execute(
            "INSERT INTO playlist (name, kind, created_at, updated_at)
             VALUES ('P', 'playlist', 0, 0)",
            [],
        )
        .unwrap();
        tx.execute(
            "INSERT INTO playlist_track (playlist_id, track_id, position)
             SELECT 1, id, row_number() OVER (ORDER BY id * 7919 % 100003) - 1 FROM track
             WHERE id % 3 = 0",
            [],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
    // What a real import ends with.
    db.optimize().unwrap();
}

fn q(offset: u32, sort: &[(TrackColumn, bool)], search: Option<&str>, list: bool) -> TrackQuery {
    TrackQuery {
        offset,
        limit: 200,
        sort: sort
            .iter()
            .map(|&(column, descending)| SortSpec { column, descending })
            .collect(),
        search: search.map(str::to_owned),
        source: if list {
            ListSource::List { id: 1.0 }
        } else {
            ListSource::Library
        },
    }
}

/// (cold ms = first call of this query, i.e. count not cached; warm median of 5; total; ids)
fn median_ms(db: &Db, query: &TrackQuery) -> (f64, f64, u32, Vec<f64>) {
    let mut times = Vec::new();
    let mut last = None;
    let t = Instant::now();
    db.track_page(query).unwrap();
    let cold = t.elapsed().as_secs_f64() * 1000.0;
    for _ in 0..5 {
        let t = Instant::now();
        let page = db.track_page(query).unwrap();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        last = Some(page);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let page = last.unwrap();
    (
        cold,
        times[2],
        page.total,
        page.rows.iter().map(|r| r.id).collect(),
    )
}

/// Reference order: a plain full-table query with no index (single-column sort, id follows the
/// sort direction, so one index serves both directions).
fn reference(db: &Db, query: &TrackQuery, expr: &str) -> Vec<f64> {
    let desc = query.sort.first().is_some_and(|s| s.descending);
    let dir = if desc { "DESC" } else { "ASC" };
    let sql = format!(
        "SELECT id FROM track t NOT INDEXED WHERE date_archived IS NULL
         ORDER BY {expr} {dir}, t.id {dir} LIMIT 200 OFFSET {}",
        query.offset
    );
    db.read(|c| {
        let mut s = c.prepare(&sql)?;
        let v = s
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(v.into_iter().map(|x| x as f64).collect())
    })
    .unwrap()
}

fn main() {
    let dir = std::env::temp_dir().join(format!("cf-page-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("bench.db")).unwrap();
    let t = Instant::now();
    build(&db);
    println!("built {N} tracks in {:.1}s\n", t.elapsed().as_secs_f64());

    let mut cases: Vec<(String, TrackQuery)> = Vec::new();
    cases.push(("default sort @0".into(), q(0, &[], None, false)));
    cases.push(("default sort @50k".into(), q(50_000, &[], None, false)));
    cases.push(("default sort @94k".into(), q(94_000, &[], None, false)));
    let cols = [
        (C::Title, "title COLLATE NOCASE"),
        (C::Artist, "artist COLLATE NOCASE"),
        (C::Album, "album COLLATE NOCASE"),
        (C::Genre, "genre COLLATE NOCASE"),
        (C::Label, "label COLLATE NOCASE"),
        (C::Bpm, "bpm"),
        (C::Key, "key_camelot"),
        (C::Duration, "duration_ms"),
        (C::Bitrate, "bitrate"),
        (C::Year, "year"),
        (C::Rating, "rating"),
        (C::Format, "format"),
        (C::DateAdded, "date_added"),
        (C::DateModified, "date_modified"),
        (C::PlayCount, "play_count"),
        (C::LastPlayed, "last_played"),
        (C::Energy, "energy"),
        (C::Size, "file_size"),
        (C::Path, "path COLLATE NOCASE"),
        (C::Comment, "comment COLLATE NOCASE"),
    ];
    let mut refs: Vec<(usize, &str)> = Vec::new();
    for (c, expr) in cols {
        for desc in [false, true] {
            let name = format!("sort {c:?} {} @50k", if desc { "desc" } else { "asc" });
            refs.push((cases.len(), expr));
            cases.push((name, q(50_000, &[(c, desc)], None, false)));
        }
    }
    let s = |o, sort: &[(C, bool)], text: &str| q(o, sort, Some(text), false);
    cases.push(("search deep".into(), s(0, &[], "deep")));
    cases.push((
        "search deep, sort title".into(),
        s(0, &[(C::Title, false)], "deep"),
    ));
    cases.push((
        "search midn*, sort bpm".into(),
        s(0, &[(C::Bpm, false)], "midn"),
    ));
    cases.push(("search dream groove".into(), s(0, &[], "dream groove")));
    cases.push(("bpm:120-128 key:8A".into(), s(0, &[], "bpm:120-128 key:8A")));
    cases.push((
        "bpm:120-128 key:8A, sort title".into(),
        s(0, &[(C::Title, false)], "bpm:120-128 key:8A"),
    ));
    cases.push((
        "genre:house, sort artist @2k".into(),
        s(2_000, &[(C::Artist, false)], "genre:house"),
    ));
    cases.push((
        "playlist (33k) default @10k".into(),
        q(10_000, &[], None, true),
    ));
    cases.push((
        "playlist sort title @10k".into(),
        q(10_000, &[(C::Title, false)], None, true),
    ));
    cases.push((
        "multi genre,artist,title desc @50k".into(),
        q(
            50_000,
            &[(C::Genre, false), (C::Artist, false), (C::Title, true)],
            None,
            false,
        ),
    ));
    cases.push((
        "multi year desc,bpm @50k".into(),
        q(50_000, &[(C::Year, true), (C::Bpm, false)], None, false),
    ));

    println!(
        "{:<38} {:>8} {:>8} {:>7}",
        "case", "cold ms", "warm ms", "total"
    );
    let mut bad = 0;
    for (i, (name, query)) in cases.iter().enumerate() {
        let (cold, ms, total, ids) = median_ms(&db, query);
        let flag = if cold > 30.0 {
            "  <-- cold over 30 ms"
        } else {
            ""
        };
        let ok = refs.iter().find(|(k, _)| *k == i).map(|(_, expr)| {
            let good = reference(&db, query, expr) == ids;
            if !good {
                bad += 1;
            }
            if good {
                "  order ok"
            } else {
                "  ORDER MISMATCH"
            }
        });
        println!(
            "{name:<38} {cold:>8.1} {ms:>8.1} {total:>7}{flag}{}",
            ok.unwrap_or("")
        );
    }
    // Playlist window: entries are the manual positions, increasing (archived entries skipped).
    let page = db.track_page(&q(10_000, &[], None, true)).unwrap();
    let entries: Vec<_> = page.rows.iter().map(|r| r.entry.unwrap()).collect();
    assert_eq!(entries.len(), 200);
    assert!(entries.windows(2).all(|w| w[0] < w[1]) && entries[0] >= 10_000);
    assert!(page.total_duration_ms > 0.0);
    // Type-ahead: the returned position holds the first row (in sort order) with the prefix.
    let sorted = q(0, &[(TrackColumn::Title, false)], None, false);
    let started = std::time::Instant::now();
    let pos = db.type_ahead(&sorted, TrackColumn::Title, "m").unwrap();
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let pos = pos.expect("some title starts with m");
    let at = db
        .track_page(&q(pos, &[(TrackColumn::Title, false)], None, false))
        .unwrap();
    let before = db
        .track_page(&q(
            pos.saturating_sub(1),
            &[(TrackColumn::Title, false)],
            None,
            false,
        ))
        .unwrap();
    let title = |p: &cf_db::library::TrackPage| p.rows[0].title.clone().unwrap_or_default();
    assert!(title(&at).to_lowercase().starts_with('m'));
    assert!(pos == 0 || !title(&before).to_lowercase().starts_with('m'));
    println!("{:<38} {ms:>8.1}  (row {pos})", "type-ahead 'm' on title");
    assert!(
        db.type_ahead(&sorted, TrackColumn::Bpm, "12")
            .unwrap()
            .is_some()
    );
    if std::env::var_os("PLAN").is_some() {
        plans(&db);
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(bad, 0, "order mismatches");
}

/// `PLAN=1`: timing and query plan of the pieces of a sorted page.
fn plans(db: &Db) {
    let stmts = [
        "SELECT count(*), total(t.duration_ms) FROM track t WHERE t.date_archived IS NULL",
        "SELECT t.id, NULL FROM track t WHERE t.date_archived IS NULL
         ORDER BY title COLLATE NOCASE ASC, t.id ASC LIMIT 200 OFFSET 50000",
        "SELECT t.id, NULL FROM track t WHERE t.date_archived IS NULL
         ORDER BY t.id LIMIT 200 OFFSET 50000",
        "SELECT count(*), total(t.duration_ms) FROM track t WHERE t.date_archived IS NULL
         AND t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH '\"deep\"*')",
        "SELECT t.id FROM track t WHERE t.date_archived IS NULL
         AND t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH '\"deep\"*')
         ORDER BY t.id LIMIT 200",
        "SELECT t.id FROM track t WHERE t.date_archived IS NULL
         AND t.id IN (SELECT rowid FROM track_fts WHERE track_fts MATCH '\"deep\"*')
         ORDER BY title COLLATE NOCASE, t.id LIMIT 200",
        "SELECT count(*) FROM track WHERE missing = 1 AND date_archived IS NULL",
    ];
    for sql in stmts {
        db.read(|c| {
            let t = Instant::now();
            let mut st = c.prepare(sql)?;
            let n = st.query_map([], |_| Ok(()))?.count();
            println!(
                "
{:.1} ms ({n} rows): {sql}",
                t.elapsed().as_secs_f64() * 1000.0
            );
            let mut st = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
            for d in st.query_map([], |r| r.get::<_, String>(3))? {
                println!("   {}", d?);
            }
            Ok(())
        })
        .unwrap();
    }
}

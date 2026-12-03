//! The measured run: PRD §5 budgets that can be checked without a UI.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use cf_db::{
    Db,
    library::{ListSource, SortSpec, TrackColumn, TrackQuery},
};
use cf_dedupe::{Item, MatchOptions, ScanKind, exact_groups, match_items};
use cf_scan::{PathPolicy, import::ArtStore};
use serde::Serialize;
use sysinfo::{ProcessesToUpdate, System};

use crate::{
    Res,
    synth::{self, Rng, VOCAB, word},
};

/// Regression tolerance against `--baseline` (TESTING.md step 4).
const REGRESSION: f64 = 0.10;
/// Differences below this (in the metric's unit) never count as a regression: timer noise.
const NOISE_FLOOR: f64 = 0.5;

type HashPair = (Option<[u8; 16]>, Option<[u8; 16]>);

#[derive(Serialize)]
struct Metric {
    name: String,
    unit: &'static str,
    value: f64,
    budget: Option<f64>,
    note: String,
}

struct NoArt;
impl ArtStore for NoArt {
    fn contains(&self, _: &str) -> bool {
        true
    }
    fn put(&self, _: &str, _: &[u8]) -> bool {
        true
    }
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn rss_mb(sys: &mut System) -> f64 {
    let Ok(pid) = sysinfo::get_current_pid() else {
        return 0.0;
    };
    sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    sys.process(pid)
        .map_or(0.0, |p| p.memory() as f64 / (1024.0 * 1024.0))
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

fn query(search: Option<String>, sort: Option<TrackColumn>, offset: u32) -> TrackQuery {
    TrackQuery {
        offset,
        limit: 200,
        sort: sort
            .map(|column| SortSpec {
                column,
                descending: false,
            })
            .into_iter()
            .collect(),
        search,
        source: ListSource::Library,
    }
}

/// Every keystroke of a few typed words (prefixes of 1..=len), common and rare, plus query syntax.
fn search_queries() -> Vec<String> {
    let mut r = Rng(0xDEAD_BEEF_CAFE_F00D);
    let mut qs = Vec::new();
    for _ in 0..16 {
        let w = word(r.zipf(VOCAB)).to_lowercase();
        for len in 1..=w.len() {
            qs.push(w[..len].to_owned());
        }
    }
    // Two-word searches typed word by word.
    for _ in 0..6 {
        let (a, b) = (
            word(r.zipf(VOCAB)).to_lowercase(),
            word(r.zipf(VOCAB)).to_lowercase(),
        );
        for len in 1..=b.len() {
            qs.push(format!("{a} {}", &b[..len]));
        }
    }
    for s in [
        "bpm:120-128",
        "key:8A",
        "bpm:120-128 key:8A",
        "genre:house",
        "genre:house bpm:120-128",
        "year:2000-2010 genre:techno",
    ] {
        qs.push(s.to_owned());
    }
    qs
}

fn bench_search(db: &Db, out: &mut Vec<Metric>) -> Res<()> {
    let qs = search_queries();
    for (label, sort) in [
        ("default sort", None),
        ("sort title", Some(TrackColumn::Title)),
    ] {
        let mut timed = Vec::with_capacity(qs.len());
        for q in &qs {
            let t = Instant::now();
            let page = db.track_page(&query(Some(q.clone()), sort, 0))?;
            timed.push((ms(t), q.as_str(), page.total));
        }
        timed.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all: Vec<f64> = timed.iter().map(|t| t.0).collect();
        // Terms of 2+ characters only (every prefix of a typed word after its first key).
        let mut long: Vec<f64> = timed
            .iter()
            .filter(|t| {
                t.1.split(' ')
                    .next_back()
                    .is_some_and(|w| w.len() >= 2 && !w.contains(':'))
                    || t.1.contains(':')
            })
            .map(|t| t.0)
            .collect();
        long.sort_by(f64::total_cmp);
        let worst: String = timed
            .iter()
            .rev()
            .take(3)
            .map(|(t, q, n)| format!("'{q}' {t:.0} ms ({n} rows)"))
            .collect::<Vec<_>>()
            .join(", ");
        out.push(Metric {
            name: format!("search p50 ({label})"),
            unit: "ms",
            value: pct(&all, 0.5),
            budget: None,
            note: format!("{} queries, cold (each query is new)", qs.len()),
        });
        out.push(Metric {
            name: format!("search p95, 2+ char terms ({label})"),
            unit: "ms",
            value: pct(&long, 0.95),
            budget: None,
            note: "info: the first key of a word matches up to half the library".into(),
        });
        out.push(Metric {
            name: format!("search p95 ({label})"),
            unit: "ms",
            value: pct(&all, 0.95),
            budget: Some(30.0),
            note: format!("slowest: {worst}"),
        });
    }
    Ok(())
}

fn bench_dupes(db: &Db, out: &mut Vec<Metric>, sys: &mut System) -> Res<f64> {
    let t = Instant::now();
    let rows = db.dupe_rows()?;
    out.push(Metric {
        name: "load dupe rows".into(),
        unit: "ms",
        value: ms(t),
        budget: None,
        note: format!("{} rows", rows.len()),
    });

    // Exact: sizes and hashes come from the cache columns, as in a rescan of a hashed library.
    let t = Instant::now();
    let items: Vec<(i64, u64)> = rows
        .iter()
        .filter_map(|r| Some((r.id, u64::try_from(r.file_size?).ok()?)))
        .collect();
    let by_id: std::collections::HashMap<i64, HashPair> = rows
        .iter()
        .map(|r| (r.id, (r.hash_partial, r.file_hash)))
        .collect();
    let groups = exact_groups(
        &items,
        &|id| by_id.get(&id).and_then(|h| h.0),
        &|id| by_id.get(&id).and_then(|h| h.1),
        &|| false,
    )?;
    out.push(Metric {
        name: "exact dupe scan (cached hashes)".into(),
        unit: "s",
        value: t.elapsed().as_secs_f64(),
        budget: Some(3.0),
        note: format!("{} groups", groups.len()),
    });

    // Fuzzy tags: artist + title + remixer, as the default Tags scan.
    let t = Instant::now();
    let fuzzy: Vec<Item> = rows
        .iter()
        .map(|r| Item {
            id: r.id,
            fields: vec![
                r.artist.clone().unwrap_or_default(),
                r.title.clone().unwrap_or_default(),
                r.remixer.clone().unwrap_or_default(),
            ],
            duration_ms: r.duration_ms,
        })
        .collect();
    let opts = MatchOptions {
        threshold: 85,
        word_weighting: true,
        match_similar_words: false,
        duration_tolerance_ms: Some(3000),
    };
    let groups = match_items(ScanKind::Tags, &fuzzy, &opts, &|| false)?;
    out.push(Metric {
        name: "fuzzy tag dupe scan".into(),
        unit: "s",
        value: t.elapsed().as_secs_f64(),
        budget: Some(10.0),
        note: format!(
            "{} groups, threshold 85, items built included",
            groups.len()
        ),
    });
    // Everything a scan holds is still alive here.
    let mem = rss_mb(sys);
    drop((rows, fuzzy, by_id));
    Ok(mem)
}

fn bench_import(dir: &Path, m: usize, out: &mut Vec<Metric>) -> Res<()> {
    let root = synth::audio_files(dir, m)?;
    let dbp = dir.join(format!("import-{m}.db"));
    for ext in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{ext}", dbp.display()));
    }
    let db = Db::open(&dbp)?;
    cf_tags::init_limits();
    let mut policy = PathPolicy::new();
    policy.add_root(&root)?;
    let guarded = policy.check(&root)?;
    let t = Instant::now();
    let report = cf_scan::import::import_folder(
        &db,
        &guarded,
        1_700_000_000_000,
        &NoArt,
        &|_, _, _| {},
        &|| false,
    )?;
    let secs = t.elapsed().as_secs_f64();
    db.optimize()?;
    let scaled = 60.0 * m as f64 / 50_000.0;
    out.push(Metric {
        name: format!("import {m} files (tags only)"),
        unit: "s",
        value: secs,
        budget: Some(scaled),
        note: format!(
            "{} imported, {} unreadable; budget 60 s per 50k files scaled linearly",
            report.imported, report.unreadable
        ),
    });
    if report.imported != m {
        return Err(format!("only {} of {m} files imported", report.imported).into());
    }
    Ok(())
}

fn compare(baseline: &Path, out: &[Metric]) -> Res<Vec<String>> {
    let base: serde_json::Value = serde_json::from_str(&fs::read_to_string(baseline)?)?;
    let mut regress = Vec::new();
    for m in out {
        let prev = base["metrics"]
            .as_array()
            .and_then(|a| a.iter().find(|b| b["name"] == m.name.as_str()))
            .and_then(|b| b["value"].as_f64());
        if let Some(prev) = prev
            && m.value > prev * (1.0 + REGRESSION)
            && m.value - prev > NOISE_FLOOR
        {
            regress.push(format!(
                "{}: {:.2} -> {:.2} {} (+{:.0} %)",
                m.name,
                prev,
                m.value,
                m.unit,
                (m.value / prev - 1.0) * 100.0
            ));
        }
    }
    Ok(regress)
}

pub(crate) fn run(
    dir: &Path,
    n: usize,
    files: usize,
    json: Option<PathBuf>,
    baseline: Option<&Path>,
) -> Res<bool> {
    let path = synth::library(dir, n)?;
    let mut sys = System::new()?;
    let mut out: Vec<Metric> = Vec::new();

    let t = Instant::now();
    let db = Db::open(&path)?;
    let first = db.track_page(&query(None, None, 0))?;
    out.push(Metric {
        name: "library open + first page (backend cold start)".into(),
        unit: "ms",
        value: ms(t),
        budget: None,
        note: format!(
            "{} rows total; UI part of the 1.5 s budget not measured",
            first.total
        ),
    });
    bench_search(&db, &mut out)?;
    let mem = bench_dupes(&db, &mut out, &mut sys)?;
    out.push(Metric {
        name: "memory with library loaded (RSS)".into(),
        unit: "MB",
        value: mem.max(rss_mb(&mut sys)),
        budget: Some(600.0),
        note: "process working set while a dupe scan holds every row; the webview is not included"
            .into(),
    });
    drop(db);
    bench_import(dir, files, &mut out)?;

    println!(
        "\n{:<52} {:>10} {:>10}  result",
        "metric", "budget", "measured"
    );
    let mut ok = true;
    for m in &out {
        let (budget, verdict) = m.budget.map_or(("-".to_owned(), "info"), |b| {
            (
                format!("< {b:.1}"),
                if m.value < b { "PASS" } else { "FAIL" },
            )
        });
        ok &= verdict != "FAIL";
        println!(
            "{:<52} {:>10} {:>7.1} {:<2}  {verdict}  ({})",
            m.name, budget, m.value, m.unit, m.note
        );
    }
    println!(
        "{:<52} {:>10} {:>10}  n/a (UI / B2)",
        "cold start to usable table (UI)", "< 1.5 s", "-"
    );
    println!(
        "{:<52} {:>10} {:>10}  n/a (UI / B2)",
        "full analysis per track", "< 400 ms", "-"
    );

    if let Some(base) = baseline {
        let regress = compare(base, &out)?;
        if regress.is_empty() {
            println!(
                "\nno regression > {:.0} % vs {}",
                REGRESSION * 100.0,
                base.display()
            );
        } else {
            ok = false;
            println!("\nREGRESSIONS vs {}:", base.display());
            for r in &regress {
                println!("  {r}");
            }
        }
    }
    if let Some(j) = json {
        let doc = serde_json::json!({ "n": n, "files": files, "metrics": out });
        fs::write(&j, serde_json::to_string_pretty(&doc)?)?;
        println!("wrote {}", j.display());
    }
    println!("\n{}", if ok { "PERF-01: PASS" } else { "PERF-01: FAIL" });
    Ok(ok)
}

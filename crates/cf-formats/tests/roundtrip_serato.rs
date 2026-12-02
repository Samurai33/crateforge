//! Release gate step 2 (docs/TESTING.md) for the Serato legacy library (`database V2`, crates,
//! smart crates, `neworder.pref`). The fixture is synthetic and built here with the crate's own
//! record encoder, then written to a real `_Serato_` folder so `load` is exercised too.
//! Serato in-file GEOB writes are Beta 2 and there is no Markers2/BeatGrid encoder yet.
#![allow(clippy::unwrap_used, clippy::panic, clippy::float_cmp)] // tests

use std::path::PathBuf;

use cf_core::snapshot::{SnapNode, Snapshot};
use cf_formats::serato::{
    self, CRATE_SEP, CRATE_VERSION, DB_FILE, DB_VERSION, Files, ORDER_FILE, Rec, SMART_SEP,
    SMART_VERSION, encode, utf16,
};

const ROOT: &str = "C:/";

fn track(rel: &str, extra: Vec<Rec>) -> Rec {
    let mut f = vec![
        Rec::text(b"ttyp", rel.rsplit('.').next().unwrap()),
        Rec::text(b"pfil", rel),
    ];
    f.extend(extra);
    Rec::new(b"otrk", encode(&f).unwrap())
}

fn entry(p: &str) -> Rec {
    Rec::new(b"otrk", encode(&[Rec::text(b"ptrk", p)]).unwrap())
}

fn crate_file(version: &str, paths: &[&str]) -> Vec<u8> {
    let mut r = vec![
        Rec::text(b"vrsn", version),
        Rec::new(
            b"ovct",
            encode(&[Rec::text(b"tvcn", "song"), Rec::text(b"tvcw", "0")]).unwrap(),
        ),
    ];
    r.extend(paths.iter().map(|p| entry(p)));
    encode(&r).unwrap()
}

const A: &str = "Música/Ibiza/Café del Mar #1.mp3";
const B: &str = "音楽/日本語.m4a";
const C: &str = "Music/plain.wav";

fn fixture() -> Files {
    let db = encode(&[
        Rec::text(b"vrsn", DB_VERSION),
        track(
            A,
            vec![
                Rec::text(b"tsng", "Café del Mar & Más"),
                Rec::text(b"tart", "Ångström"),
                Rec::text(b"talb", "Ibiza <Live>"),
                Rec::text(b"tgen", "Deep House"),
                Rec::text(b"tcom", "opener"),
                Rec::text(b"tgrp", "Warm-up"),
                Rec::text(b"tcmp", "Comp"),
                Rec::text(b"tlbl", "Têxtil"),
                Rec::text(b"trmx", "DJ Ré"),
                Rec::text(b"tkey", "Am"),
                Rec::text(b"tbpm", "123.45"),
                Rec::text(b"ttyr", "2019"),
                Rec::text(b"tlen", "06:12.25"),
                Rec::text(b"tsmp", "44.1k"),
                Rec::text(b"tbit", "320.0kbps"),
                Rec::u32(b"utkn", 4),
                Rec::u32(b"udsc", 1),
                Rec::u32(b"utpc", 12),
                Rec::u32(b"uadd", 1_623_751_200),
                Rec::u32(b"ulbl", 0xFF_9999),
                // Unknown record Serato (or a newer version) wrote: must survive byte for byte.
                Rec::new(b"zzzz", vec![1, 2, 3, 4, 5]),
                Rec::bool(b"bgls", true),
            ],
        ),
        track(
            B,
            vec![
                Rec::text(b"tsng", "日本語のタイトル"),
                Rec::text(b"tart", "アーティスト"),
                Rec::text(b"tbpm", "100.00"),
                Rec::text(b"tlen", "03:20.50"),
                Rec::u32(b"uadd", 1_600_000_000),
            ],
        ),
        track(
            C,
            vec![Rec::text(b"tsng", "Plain"), Rec::text(b"tbpm", "132.00")],
        ),
        Rec::new(b"oses", vec![9, 9, 9]), // top-level record we do not know
    ])
    .unwrap();
    let order = utf16(&format!(
        "[begin record]\n[crate]Sets\n[crate]Sets{CRATE_SEP}Summer\n[crate]Zeta\n[crate]Alpha {{unicode}} 日本\n[end record]\n"
    ));
    Files {
        database: Some(db),
        crates: vec![
            // Sorted by name like `load` does.
            (
                "Alpha {unicode} 日本".into(),
                crate_file(CRATE_VERSION, &[B]),
            ),
            ("Sets".into(), crate_file(CRATE_VERSION, &[C])),
            (
                format!("Sets{CRATE_SEP}Summer"),
                // Order matters and the repeat is kept (PL-13).
                crate_file(CRATE_VERSION, &[B, A, C, A]),
            ),
            ("Zeta".into(), crate_file(CRATE_VERSION, &[A])),
        ],
        smart: vec![(
            format!("Smart{SMART_SEP}House"),
            crate_file(SMART_VERSION, &[A]),
        )],
        order: Some(order),
    }
}

fn apply(original: &Files, plan: &serato::WritePlan) -> Files {
    let mut out = original.clone();
    for (rel, bytes) in &plan.files {
        if rel == DB_FILE {
            out.database = Some(bytes.clone());
        } else if rel == ORDER_FILE {
            out.order = Some(bytes.clone());
        } else if let Some(name) = rel
            .strip_prefix("Subcrates/")
            .and_then(|n| n.strip_suffix(".crate"))
        {
            match out.crates.iter_mut().find(|(n, _)| n == name) {
                Some(slot) => slot.1.clone_from(bytes),
                None => out.crates.push((name.to_owned(), bytes.clone())),
            }
        } else {
            panic!("unexpected plan file {rel}");
        }
    }
    out.crates.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn tmp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("cf-serato-rt-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn lists(s: &Snapshot) -> Vec<(String, Vec<String>)> {
    fn walk(s: &Snapshot, nodes: &[SnapNode], prefix: &str, out: &mut Vec<(String, Vec<String>)>) {
        for n in nodes {
            match n {
                SnapNode::Folder { name, children } => {
                    walk(s, children, &format!("{prefix}{name}/"), out);
                }
                SnapNode::Playlist { name, entries } => out.push((
                    format!("{prefix}{name}"),
                    entries
                        .iter()
                        .map(|e| {
                            s.tracks
                                .iter()
                                .find(|t| &t.external_id == e)
                                .unwrap()
                                .path
                                .clone()
                                .unwrap()
                        })
                        .collect(),
                )),
            }
        }
    }
    let mut out = Vec::new();
    walk(s, &s.playlists, "", &mut out);
    out
}

#[test]
fn load_from_disk_matches_the_built_files() {
    let files = fixture();
    let dir = tmp_dir("load");
    std::fs::write(dir.join(DB_FILE), files.database.as_ref().unwrap()).unwrap();
    std::fs::write(dir.join(ORDER_FILE), files.order.as_ref().unwrap()).unwrap();
    std::fs::create_dir_all(dir.join("Subcrates")).unwrap();
    std::fs::create_dir_all(dir.join("SmartCrates")).unwrap();
    for (n, b) in &files.crates {
        std::fs::write(dir.join("Subcrates").join(format!("{n}.crate")), b).unwrap();
    }
    for (n, b) in &files.smart {
        std::fs::write(dir.join("SmartCrates").join(format!("{n}.scrate")), b).unwrap();
    }
    let loaded = serato::load(&dir).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(loaded.database, files.database);
    assert_eq!(loaded.order, files.order);
    assert_eq!(loaded.crates, files.crates);
    assert_eq!(loaded.smart, files.smart);
    assert_eq!(
        serato::read(&loaded, ROOT).unwrap(),
        serato::read(&files, ROOT).unwrap()
    );
}

#[test]
fn fixture_reads_everything() {
    let s = serato::read(&fixture(), ROOT).unwrap();
    assert_eq!(s.tracks.len(), 3);
    let t = &s.tracks[0];
    assert_eq!(
        t.path.as_deref(),
        Some("C:/Música/Ibiza/Café del Mar #1.mp3")
    );
    assert_eq!(t.title.as_deref(), Some("Café del Mar & Más"));
    assert_eq!(t.key.as_deref(), Some("Am"));
    assert_eq!(t.bpm, Some(123.45));
    assert_eq!(t.year, Some(2019));
    assert_eq!(t.play_count, Some(12));
    assert_eq!(t.color, Some(0xFF_9999));
    assert_eq!(t.duration_ms, Some(372_250.0));
    let l = lists(&s);
    // neworder.pref decides the order; smart crates come last as plain lists.
    let names: Vec<_> = l.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(
        names,
        [
            "Sets/Sets",
            "Sets/Summer",
            "Zeta",
            "Alpha {unicode} 日本",
            "Smart/House"
        ]
    );
    let summer = &l[1].1;
    assert_eq!(summer.len(), 4);
    assert_eq!(summer[1], summer[3]);
}

#[test]
fn unchanged_snapshot_writes_nothing() {
    // SAFE-01: exporting what we just read must not touch a single file.
    let files = fixture();
    let snap = serato::read(&files, ROOT).unwrap();
    let plan = serato::write(&snap, &files, ROOT).unwrap();
    assert!(
        plan.files.is_empty(),
        "wrote {:?}",
        plan.files.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    assert_eq!((plan.tracks_added, plan.tracks_updated), (0, 0));
    assert_eq!((plan.crates_added, plan.crates_updated), (0, 0));
}

#[test]
fn edits_round_trip_and_unknown_records_survive() {
    let files = fixture();
    let mut snap = serato::read(&files, ROOT).unwrap();
    snap.tracks[0].title = Some("Renamed Ü".to_owned());
    snap.tracks[0].bpm = Some(124.0);
    // Reorder the crate and add a new playlist inside a folder plus a brand-new track.
    snap.tracks.push(cf_core::snapshot::SnapTrack {
        external_id: "Music/new.flac".into(),
        path: Some("C:/Music/new.flac".into()),
        title: Some("New".into()),
        artist: Some("Fresh".into()),
        duration_ms: Some(61_500.0),
        ..Default::default()
    });
    let SnapNode::Folder { children, .. } = &mut snap.playlists[0] else {
        panic!("folder");
    };
    let SnapNode::Playlist { entries, .. } = &mut children[1] else {
        panic!("summer");
    };
    entries.reverse();
    entries.push("Music/new.flac".into());
    snap.playlists.push(SnapNode::Playlist {
        name: "Brand ✨ New".into(),
        entries: vec!["Music/new.flac".into(), "Music/new.flac".into()],
    });

    let plan = serato::write(&snap, &files, ROOT).unwrap();
    assert_eq!(plan.tracks_added, 1);
    assert_eq!(plan.tracks_updated, 1);
    assert_eq!(plan.crates_added, 1);
    let after = apply(&files, &plan);
    let re = serato::read(&after, ROOT).unwrap();
    assert_eq!(re.tracks.len(), 4);
    assert_eq!(re.tracks[0].title.as_deref(), Some("Renamed Ü"));
    assert_eq!(re.tracks[0].bpm, Some(124.0));
    assert_eq!(re.tracks[3].artist.as_deref(), Some("Fresh"));
    assert_eq!(re.tracks[3].duration_ms, Some(61_500.0));
    assert_eq!(lists(&re), {
        let mut want = lists(&snap);
        // New crates go after the existing ones in neworder.pref; smart crates stay last.
        let brand = want.iter().position(|(n, _)| n == "Brand ✨ New").unwrap();
        let b = want.remove(brand);
        let smart = want.iter().position(|(n, _)| n == "Smart/House").unwrap();
        want.insert(smart, b);
        want
    });

    // Records we do not model are kept byte for byte.
    let top = serato::parse(after.database.as_ref().unwrap(), 100).unwrap();
    assert!(top.iter().any(|r| r.is(b"oses") && r.data == [9, 9, 9]));
    let first = top.iter().find(|r| r.is(b"otrk")).unwrap();
    let fields = serato::parse(&first.data, 100).unwrap();
    assert!(
        fields
            .iter()
            .any(|r| r.is(b"zzzz") && r.data == [1, 2, 3, 4, 5])
    );
    assert!(fields.iter().any(|r| r.is(b"bgls")));
    // Crate header columns (`ovct`) of the untouched crates are unchanged.
    assert_eq!(
        after.crates.iter().find(|c| c.0 == "Zeta"),
        files.crates.iter().find(|c| c.0 == "Zeta")
    );
    // The smart crate file is never rewritten.
    assert_eq!(after.smart, files.smart);

    // Idempotent: exporting the re-read snapshot over the written files changes nothing.
    let plan2 = serato::write(&re, &after, ROOT).unwrap();
    assert!(
        plan2.files.is_empty(),
        "wrote {:?}",
        plan2.files.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
}

#[test]
fn fresh_export_into_an_empty_folder_round_trips() {
    let snap = serato::read(&fixture(), ROOT).unwrap();
    // Our own snapshot (smart crate already a list) into a folder with no Serato files.
    let empty = Files::default();
    let plan = serato::write(&snap, &empty, ROOT).unwrap();
    let after = apply(&empty, &plan);
    let re = serato::read(&after, ROOT).unwrap();
    assert_eq!(re.tracks.len(), snap.tracks.len());
    for (x, y) in snap.tracks.iter().zip(&re.tracks) {
        assert_eq!(x.path, y.path);
        assert_eq!(x.title, y.title);
        assert_eq!(x.artist, y.artist);
        assert_eq!(x.key, y.key);
        assert_eq!(x.year, y.year);
        assert_eq!(x.bpm, y.bpm);
        assert_eq!(x.duration_ms, y.duration_ms);
        assert_eq!(x.date_added_ms, y.date_added_ms);
    }
    // Same lists, same order inside each, repeats kept (tree shape compared by names).
    let mut want = lists(&snap);
    let mut got = lists(&re);
    want.sort();
    got.sort();
    assert_eq!(want, got);
    // Idempotent.
    assert!(serato::write(&re, &after, ROOT).unwrap().files.is_empty());
}

#[test]
fn streaming_tracks_and_other_drives_are_not_written() {
    let files = fixture();
    let mut snap = serato::read(&files, ROOT).unwrap();
    snap.tracks.push(cf_core::snapshot::SnapTrack {
        external_id: "s1".into(),
        stream_uri: Some("spotify:track:x".into()),
        ..Default::default()
    });
    snap.tracks.push(cf_core::snapshot::SnapTrack {
        external_id: "d1".into(),
        path: Some("D:/Other/drive.mp3".into()),
        ..Default::default()
    });
    let plan = serato::write(&snap, &files, ROOT).unwrap();
    assert_eq!(plan.other_drive, ["D:/Other/drive.mp3"]);
    assert_eq!(plan.tracks_added, 0);
}

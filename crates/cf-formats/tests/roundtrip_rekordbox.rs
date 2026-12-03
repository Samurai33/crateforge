//! Release gate step 2 (docs/TESTING.md): Rekordbox XML import -> export -> re-import is lossless
//! for everything the XML can express, and export is idempotent.
#![allow(clippy::unwrap_used, clippy::panic, clippy::float_cmp)] // tests

use cf_core::snapshot::{CueKind, DjApp, SnapNode, Snapshot};
use cf_formats::rekordbox::{read, write};

const FIXTURE: &[u8] = include_bytes!("fixtures/rekordbox/collection.xml");

fn export(s: &Snapshot) -> Vec<u8> {
    let mut out = Vec::new();
    write(s, &mut out).unwrap();
    out
}

fn names(nodes: &[SnapNode], out: &mut Vec<String>) {
    for n in nodes {
        match n {
            SnapNode::Folder { name, children } => {
                out.push(format!("F:{name}"));
                names(children, out);
            }
            SnapNode::Playlist { name, entries } => out.push(format!("P:{name}:{}", entries.len())),
        }
    }
}

#[test]
fn fixture_reads_everything() {
    let s = read(FIXTURE).unwrap();
    assert_eq!(s.app, Some(DjApp::Rekordbox));
    assert_eq!(s.tracks.len(), 5);
    let t = &s.tracks[0];
    assert_eq!(
        t.title.as_deref(),
        Some("Café del Mar (Extended & Remastered)")
    );
    assert_eq!(
        t.path.as_deref(),
        Some("C:/Música/Ibiza [2019]/Café del Mar #1.mp3")
    );
    assert_eq!(t.rating, Some(4));
    assert_eq!(t.grid.len(), 3);
    assert_eq!(t.cues.len(), 7);
    let hot: Vec<_> = t.cues.iter().filter(|c| c.kind == CueKind::Hot).collect();
    assert_eq!(
        hot.iter().map(|c| c.slot).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(7)]
    );
    assert_eq!(hot[1].color, Some(0xFF_000A));
    assert_eq!(hot[1].label.as_deref(), Some("Drop"));
    assert_eq!(s.tracks[2].path, None);
    assert!(s.tracks[2].stream_uri.is_some());
    let mut n = Vec::new();
    names(&s.playlists, &mut n);
    assert_eq!(
        n,
        [
            "F:Sets 2024",
            "F:Summer",
            "P:Beach – Day 1:4",
            "P:Warm & Fuzzy:2",
            "P:Empty:0",
            "P:Zeta:1"
        ]
    );
}

#[test]
fn import_export_reimport_is_identical() {
    let a = read(FIXTURE).unwrap();
    let b = read(export(&a).as_slice()).unwrap();
    // Everything, including external ids (all numeric and unique in the fixture).
    assert_eq!(a.tracks, b.tracks);
    assert_eq!(a.playlists, b.playlists);
    assert_eq!(a.app, b.app);
}

#[test]
fn export_is_idempotent() {
    let a = read(FIXTURE).unwrap();
    let bytes1 = export(&a);
    let b = read(bytes1.as_slice()).unwrap();
    let bytes2 = export(&b);
    assert_eq!(bytes1, bytes2);
    let c = read(bytes2.as_slice()).unwrap();
    assert_eq!(export(&c), bytes2);
}

#[test]
fn repeated_track_keeps_order_and_repeats() {
    let a = read(FIXTURE).unwrap();
    let b = read(export(&a).as_slice()).unwrap();
    let SnapNode::Folder { children, .. } = &b.playlists[0] else {
        panic!("folder expected");
    };
    let SnapNode::Folder {
        children: inner, ..
    } = &children[0]
    else {
        panic!("inner folder expected");
    };
    let SnapNode::Playlist { entries, .. } = &inner[0] else {
        panic!("playlist expected");
    };
    assert_eq!(entries, &["104", "101", "102", "101"]);
}

#[test]
fn non_numeric_ids_are_renumbered_consistently() {
    let mut a = read(FIXTURE).unwrap();
    a.tracks[0].external_id = "abc".to_owned();
    a.tracks[1].external_id = "abc".to_owned();
    let SnapNode::Folder { children, .. } = &mut a.playlists[0] else {
        panic!("folder expected");
    };
    let SnapNode::Playlist { entries, .. } = &mut children[1] else {
        panic!("playlist expected");
    };
    *entries = vec!["abc".to_owned(), "103".to_owned()];
    let b = read(export(&a).as_slice()).unwrap();
    let ids: std::collections::HashSet<_> = b.tracks.iter().map(|t| &t.external_id).collect();
    assert_eq!(ids.len(), b.tracks.len());
    assert_eq!(b.tracks[0].title, a.tracks[0].title);
    let SnapNode::Folder { children, .. } = &b.playlists[0] else {
        panic!("folder expected");
    };
    let SnapNode::Playlist { entries, .. } = &children[1] else {
        panic!("playlist expected");
    };
    // The duplicated id resolves to the first track that carries it.
    assert_eq!(entries[0], b.tracks[0].external_id);
    assert_eq!(entries[1], "103");
}

#[test]
fn unrepresentable_fields_are_dropped_not_corrupted() {
    // Rekordbox XML has no album-artist field: it vanishes, nothing else moves.
    let mut a = read(FIXTURE).unwrap();
    a.tracks[0].album_artist = Some("AA".to_owned());
    let b = read(export(&a).as_slice()).unwrap();
    assert_eq!(b.tracks[0].album_artist, None);
    a.tracks[0].album_artist = None;
    assert_eq!(a.tracks, b.tracks);
}

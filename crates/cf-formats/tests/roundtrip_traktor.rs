//! Release gate step 2 (docs/TESTING.md): Traktor NML import -> export -> re-import.
#![allow(clippy::unwrap_used, clippy::panic, clippy::float_cmp)] // tests

use cf_core::snapshot::{CueKind, DjApp, SnapNode, Snapshot};
use cf_formats::traktor::{read, write};

const FIXTURE: &[u8] = include_bytes!("fixtures/traktor/collection.nml");

/// Keys may come back in another spelling (`1d` -> `C`); compare the key itself.
fn norm(mut s: Snapshot) -> Snapshot {
    for t in &mut s.tracks {
        t.key = t
            .key
            .as_deref()
            .and_then(cf_core::key::parse_key)
            .map(|k| k.camelot.to_owned());
    }
    s
}

fn export_fresh(s: &Snapshot) -> Vec<u8> {
    let mut out = Vec::new();
    write(s, None, false, &mut out).unwrap();
    out
}

fn export_merged(s: &Snapshot, original: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    write(s, Some(original), false, &mut out).unwrap();
    out
}

#[test]
fn fixture_reads_everything() {
    let s = read(FIXTURE).unwrap();
    assert_eq!(s.app, Some(DjApp::Traktor));
    assert_eq!(s.tracks.len(), 4);
    let t = &s.tracks[0];
    assert_eq!(t.title.as_deref(), Some("Café del Mar & Más \"Ext\""));
    assert_eq!(
        t.path.as_deref(),
        Some("C:/Música/Ibiza [2019]/Café del Mar #1.mp3")
    );
    assert_eq!(t.producer.as_deref(), Some("Prod Ü"));
    assert_eq!(t.comment2.as_deref(), Some("note two"));
    assert_eq!(t.rating, Some(4));
    assert_eq!(t.grid.len(), 2);
    let hot: Vec<_> = t.cues.iter().filter(|c| c.kind == CueKind::Hot).collect();
    assert_eq!(
        hot.iter().map(|c| c.slot).collect::<Vec<_>>(),
        [Some(0), Some(1), Some(7)]
    );
    assert_eq!(
        t.cues.iter().filter(|c| c.kind == CueKind::Memory).count(),
        2
    );
    assert_eq!(t.cues.iter().filter(|c| c.kind == CueKind::Loop).count(), 2);
    // The smartlist is not read (kept on write); the recordings list is a plain playlist.
    let SnapNode::Folder { name, children } = &s.playlists[0] else {
        panic!("folder expected");
    };
    assert_eq!(name, "Sets 2024");
    assert_eq!(children.len(), 2);
}

#[test]
fn fresh_import_export_reimport_is_identical() {
    let a = read(FIXTURE).unwrap();
    let b = read(export_fresh(&a).as_slice()).unwrap();
    assert_eq!(norm(a.clone()).tracks, norm(b.clone()).tracks);
    assert_eq!(a.playlists, b.playlists);
}

#[test]
fn merged_import_export_reimport_is_identical() {
    let a = read(FIXTURE).unwrap();
    let b = read(export_merged(&a, FIXTURE).as_slice()).unwrap();
    assert_eq!(norm(a.clone()).tracks, norm(b.clone()).tracks);
    assert_eq!(a.playlists, b.playlists);
}

#[test]
fn fresh_export_is_idempotent() {
    let a = read(FIXTURE).unwrap();
    let bytes1 = export_fresh(&a);
    let b = read(bytes1.as_slice()).unwrap();
    assert_eq!(export_fresh(&b), bytes1);
}

#[test]
fn merged_export_is_idempotent_and_keeps_unknown() {
    let a = read(FIXTURE).unwrap();
    let bytes1 = export_merged(&a, FIXTURE);
    let text = String::from_utf8(bytes1.clone()).unwrap();
    for needle in [
        "<SOMETHING_NEW KEEP=\"me\">",
        "<NESTED A=\"1\">",
        "<STEMS>",
        "AUDIO_ID=\"AQAAAA==\"",
        "<LOUDNESS PEAK_DB=\"-0.5\"",
        "MODIFIED_TIME=\"43200\"",
        "FLAGS=\"28\"",
        "<MODIFICATION_INFO",
        "<INDEXING>",
        "SEARCH_EXPRESSION",
        "UUID=\"bbbb-1\"",
        "$RECORDINGS",
        "<SETS ENTRIES=\"0\">",
    ] {
        assert!(text.contains(needle), "lost {needle}");
    }
    // Re-exporting what we just wrote, over what we just wrote, changes nothing.
    let b = read(bytes1.as_slice()).unwrap();
    let bytes2 = export_merged(&b, &bytes1);
    assert_eq!(bytes1, bytes2);
}

#[test]
fn merged_noop_export_preserves_every_entry_byte_for_unmodeled_data() {
    // Entries we do not touch keep every attribute: only modeled values may be re-spelled.
    let a = read(FIXTURE).unwrap();
    let text = String::from_utf8(export_merged(&a, FIXTURE)).unwrap();
    assert!(text.contains("Samsung track"));
    assert!(text.contains("日本語のタイトル"));
    assert!(text.contains("VOLUMEID=\"abc123\""));
}

#[test]
fn smartlist_survives_playlist_rewrite() {
    let mut a = read(FIXTURE).unwrap();
    a.playlists.push(SnapNode::Playlist {
        name: "Added".to_owned(),
        entries: vec![
            a.tracks[1].external_id.clone(),
            a.tracks[1].external_id.clone(),
        ],
    });
    let bytes = export_merged(&a, FIXTURE);
    assert!(
        String::from_utf8(bytes.clone())
            .unwrap()
            .contains("House 120+")
    );
    let b = read(bytes.as_slice()).unwrap();
    assert_eq!(a.playlists, b.playlists);
}

#[test]
fn grid_markers_with_distinct_bpms_collapse_to_the_track_bpm() {
    // The NML stores one BPM per track plus AutoGrid anchors: a fluid grid cannot round-trip
    // (documented loss; the sync preview reports it). Positions and count survive.
    let mut a = read(FIXTURE).unwrap();
    a.tracks[0].grid[1].bpm = 125.5;
    let b = read(export_fresh(&a).as_slice()).unwrap();
    assert_eq!(b.tracks[0].grid.len(), 2);
    assert_eq!(b.tracks[0].grid[1].pos_ms, 120_500.0);
    assert!((b.tracks[0].grid[1].bpm - 123.45).abs() < 1e-9);
}

#[test]
fn cue_colors_are_not_expressible() {
    let mut a = read(FIXTURE).unwrap();
    a.tracks[0].cues[0].color = Some(0xFF_0000);
    let b = read(export_fresh(&a).as_slice()).unwrap();
    assert_eq!(b.tracks[0].cues[0].color, None);
}

#[test]
fn merged_keeps_release_date_unless_year_changes() {
    let mut a = read(FIXTURE).unwrap();
    let text = String::from_utf8(export_merged(&a, FIXTURE)).unwrap();
    assert!(text.contains("RELEASE_DATE=\"2019/5/1\""));
    a.tracks[0].year = Some(2020);
    let text = String::from_utf8(export_merged(&a, FIXTURE)).unwrap();
    assert!(text.contains("RELEASE_DATE=\"2020/1/1\""));
    assert_eq!(read(text.as_bytes()).unwrap().tracks[0].year, Some(2020));
}

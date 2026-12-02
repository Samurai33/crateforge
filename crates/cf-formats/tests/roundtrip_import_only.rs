//! Release gate step 2 for the import-only sources (Apple Music XML, M3U/M3U8, folders): the
//! import parses what the fixture says, and what we then export to the other apps survives.
#![allow(clippy::unwrap_used, clippy::panic, clippy::float_cmp)] // tests

use std::io::Cursor;

use cf_core::snapshot::{DjApp, SnapNode, Snapshot};
use cf_formats::{apple, folders, m3u, rekordbox, traktor};

const APPLE: &[u8] = include_bytes!("fixtures/apple/Library.xml");
const M3U: &[u8] = include_bytes!("fixtures/m3u/set.m3u8");

fn apple_snap() -> Snapshot {
    apple::read(Cursor::new(APPLE)).unwrap()
}

#[test]
fn apple_fixture_reads_everything() {
    let s = apple_snap();
    assert_eq!(s.app, Some(DjApp::AppleMusic));
    assert_eq!(s.version.as_deref(), Some("1.4.3.5"));
    assert_eq!(s.tracks.len(), 3);
    let t = &s.tracks[0];
    assert_eq!(t.external_id, "501");
    assert_eq!(t.title.as_deref(), Some("Café del Mar & Más"));
    assert_eq!(t.album_artist.as_deref(), Some("Various"));
    assert_eq!(
        t.path.as_deref(),
        Some("/Users/me/Music/Ibiza/Café del Mar.mp3")
    );
    assert_eq!(t.rating, Some(4));
    assert_eq!(t.duration_ms, Some(372_250.0));
    assert_eq!(t.year, Some(2019));
    assert_eq!(t.play_count, Some(12));
    assert_eq!(s.tracks[1].rating, Some(5));
    assert_eq!(s.tracks[1].path.as_deref(), Some("D:/音楽/日本語.m4a"));
    assert_eq!(s.tracks[2].path, None);
    // The master "Library" list is skipped; folders nest; the repeat is kept.
    assert_eq!(s.playlists.len(), 1);
    let SnapNode::Folder { name, children } = &s.playlists[0] else {
        panic!("folder");
    };
    assert_eq!(name, "Sets");
    assert_eq!(children.len(), 2);
    let SnapNode::Folder {
        children: inner, ..
    } = &children[0]
    else {
        panic!("inner folder");
    };
    assert_eq!(
        inner[0],
        SnapNode::Playlist {
            name: "Beach – Day 1".into(),
            entries: vec!["502".into(), "501".into(), "502".into()],
        }
    );
}

#[test]
fn apple_to_rekordbox_and_back_keeps_what_the_xml_can_hold() {
    let a = apple_snap();
    let mut xml = Vec::new();
    rekordbox::write(&a, &mut xml).unwrap();
    let b = rekordbox::read(xml.as_slice()).unwrap();
    assert_eq!(a.tracks.len(), b.tracks.len());
    for (x, y) in a.tracks.iter().zip(&b.tracks) {
        assert_eq!(x.title, y.title);
        assert_eq!(x.artist, y.artist);
        assert_eq!(x.path, y.path);
        assert_eq!(x.stream_uri, y.stream_uri);
        assert_eq!(x.rating, y.rating);
        assert_eq!(x.year, y.year);
        assert_eq!(x.play_count, y.play_count);
        assert_eq!(
            x.date_added_ms.map(|d| d / 86_400_000),
            y.date_added_ms.map(|d| d / 86_400_000)
        );
    }
    // Repeat and order survive the id renumbering (entries are positional ids).
    let entries = |s: &Snapshot| -> Vec<String> {
        let SnapNode::Folder { children, .. } = &s.playlists[0] else {
            panic!("folder");
        };
        let SnapNode::Folder {
            children: inner, ..
        } = &children[0]
        else {
            panic!("inner");
        };
        let SnapNode::Playlist { entries, .. } = &inner[0] else {
            panic!("playlist");
        };
        entries
            .iter()
            .map(|e| {
                let at = b.tracks.iter().position(|t| &t.external_id == e).unwrap();
                format!("{at}")
            })
            .collect()
    };
    assert_eq!(entries(&b), ["1", "0", "1"]);
}

#[test]
fn apple_to_traktor_keeps_tracks_and_playlist_order() {
    let a = apple_snap();
    // The streaming reference has no file: Traktor cannot hold it (dropped, not an error).
    let mut nml = Vec::new();
    traktor::write(&a, None, false, &mut nml).unwrap();
    let b = traktor::read(nml.as_slice()).unwrap();
    let with_path: Vec<_> = a.tracks.iter().filter(|t| t.path.is_some()).collect();
    assert_eq!(b.tracks.len(), with_path.len());
    for (x, y) in with_path.iter().zip(&b.tracks) {
        assert_eq!(x.title, y.title);
        assert_eq!(x.path, y.path);
        assert_eq!(x.rating, y.rating);
    }
    let SnapNode::Folder { children, .. } = &b.playlists[0] else {
        panic!("folder");
    };
    let SnapNode::Folder {
        children: inner, ..
    } = &children[0]
    else {
        panic!("inner");
    };
    let SnapNode::Playlist { entries, .. } = &inner[0] else {
        panic!("playlist");
    };
    let paths: Vec<_> = entries
        .iter()
        .map(|e| {
            b.tracks
                .iter()
                .find(|t| &t.external_id == e)
                .and_then(|t| t.path.clone())
                .unwrap()
        })
        .collect();
    assert_eq!(
        paths,
        [
            "D:/音楽/日本語.m4a",
            "/Users/me/Music/Ibiza/Café del Mar.mp3",
            "D:/音楽/日本語.m4a"
        ]
    );
}

#[test]
fn m3u_fixture_reads_and_round_trips() {
    let a = m3u::read(M3U, Some("D:/Sets")).unwrap();
    assert_eq!(a.tracks.len(), 4);
    assert_eq!(a.tracks[0].artist.as_deref(), Some("Ångström"));
    assert_eq!(a.tracks[0].title.as_deref(), Some("Café del Mar"));
    assert_eq!(a.tracks[0].duration_ms, Some(372_000.0));
    assert_eq!(
        a.tracks[2].path.as_deref(),
        Some("D:/Sets/sub/plain track.wav")
    );
    assert_eq!(
        a.tracks[3].stream_uri.as_deref(),
        Some("https://example.com/stream/1")
    );
    let SnapNode::Playlist { name, entries } = &a.playlists[0] else {
        panic!("playlist");
    };
    assert_eq!(name, "Beach – Day 1 ☀");
    assert_eq!(entries, &["1", "2", "3", "1", "4"]);

    // Export in playlist order (repeats included), re-import: same playlist.
    let ordered: Vec<_> = entries
        .iter()
        .map(|e| {
            a.tracks
                .iter()
                .find(|t| &t.external_id == e)
                .unwrap()
                .clone()
        })
        .collect();
    let mut out = Vec::new();
    m3u::write(name, &ordered, &mut out).unwrap();
    let b = m3u::read(out.as_slice(), None).unwrap();
    let SnapNode::Playlist {
        name: n2,
        entries: e2,
    } = &b.playlists[0]
    else {
        panic!("playlist");
    };
    assert_eq!(n2, name);
    assert_eq!(e2.len(), 5);
    assert_eq!(e2[0], e2[3]);
    let key = |s: &Snapshot, id: &String| {
        let t = s.tracks.iter().find(|t| &t.external_id == id).unwrap();
        (
            t.path.clone(),
            t.stream_uri.clone(),
            t.title.clone(),
            t.artist.clone(),
            t.duration_ms,
        )
    };
    for (x, y) in entries.iter().zip(e2) {
        assert_eq!(key(&a, x), key(&b, y));
    }
    // Idempotent: writing what we re-read gives the same bytes.
    let again: Vec<_> = e2
        .iter()
        .map(|e| {
            b.tracks
                .iter()
                .find(|t| &t.external_id == e)
                .unwrap()
                .clone()
        })
        .collect();
    let mut out2 = Vec::new();
    m3u::write(n2, &again, &mut out2).unwrap();
    assert_eq!(out, out2);
}

#[test]
fn folders_tree_is_stable_through_rekordbox() {
    let files: Vec<String> = [
        "D:/Música/A/x.mp3",
        "D:/Música/A/Sub/y.flac",
        "D:/Música/B/z.wav",
        "D:/Música/root.mp3",
    ]
    .map(String::from)
    .into();
    let a = folders::tree("D:/Música", "Música", &files).unwrap();
    let mut xml = Vec::new();
    rekordbox::write(&a, &mut xml).unwrap();
    let b = rekordbox::read(xml.as_slice()).unwrap();
    assert_eq!(a.tracks.len(), b.tracks.len());
    // Same tree shape and order, entries resolved to the same files.
    let shape = |s: &Snapshot| {
        fn walk(s: &Snapshot, nodes: &[SnapNode], out: &mut Vec<String>) {
            for n in nodes {
                match n {
                    SnapNode::Folder { name, children } => {
                        out.push(format!("F:{name}"));
                        walk(s, children, out);
                    }
                    SnapNode::Playlist { name, entries } => {
                        let paths: Vec<_> = entries
                            .iter()
                            .map(|e| {
                                s.tracks
                                    .iter()
                                    .find(|t| &t.external_id == e)
                                    .and_then(|t| t.path.clone())
                                    .unwrap()
                            })
                            .collect();
                        out.push(format!("P:{name}:{}", paths.join("|")));
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(s, &s.playlists, &mut out);
        out
    };
    assert_eq!(shape(&a), shape(&b));
}

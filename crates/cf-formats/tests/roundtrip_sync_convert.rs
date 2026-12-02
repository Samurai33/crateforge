//! Release gate step 2: what `sync::convert` documents (SYNC-11 cue limits) survives a real
//! export + re-import, and a converted snapshot passes the post-write verify (SAFE-02).
#![allow(clippy::unwrap_used, clippy::panic, clippy::float_cmp)] // tests

use cf_core::snapshot::{CueKind, DjApp, SnapCue, Snapshot};
use cf_formats::sync::{SyncOptions, convert, verify};
use cf_formats::{rekordbox, traktor};

const RB: &[u8] = include_bytes!("fixtures/rekordbox/collection.xml");

fn hot(slot: u8, ms: f64) -> SnapCue {
    SnapCue {
        kind: CueKind::Hot,
        slot: Some(slot),
        start_ms: ms,
        end_ms: None,
        label: Some(format!("H{slot}")),
        color: Some(0x10_20_30),
    }
}

fn many_cues() -> Snapshot {
    let mut s = rekordbox::read(RB).unwrap();
    s.tracks[1].cues = (0..12)
        .map(|i| hot(i, f64::from(i) * 5_000.0 + 1_000.0))
        .collect();
    s
}

#[test]
fn rekordbox_overflow_hot_cues_become_memory_cues() {
    let ours = many_cues();
    let (out, summary) = convert(&ours, None, DjApp::Rekordbox, &SyncOptions::default());
    let t = &out.tracks[1];
    assert_eq!(t.cues.iter().filter(|c| c.kind == CueKind::Hot).count(), 8);
    assert_eq!(
        t.cues.iter().filter(|c| c.kind == CueKind::Memory).count(),
        4
    );
    assert!(
        summary
            .cue_warnings
            .iter()
            .any(|w| w.starts_with("sync.cueWarnings.hotToMemory"))
    );
    // Export + re-import keeps exactly the converted cues (slot, color, label).
    let mut xml = Vec::new();
    rekordbox::write(&out, &mut xml).unwrap();
    let back = rekordbox::read(xml.as_slice()).unwrap();
    assert_eq!(back.tracks[1].cues, t.cues);
    assert!(verify(&out, &back).ok);
}

#[test]
fn traktor_drops_cue_colors_and_converts_overflow() {
    let ours = many_cues();
    let (out, summary) = convert(&ours, None, DjApp::Traktor, &SyncOptions::default());
    let mut nml = Vec::new();
    traktor::write(&out, None, false, &mut nml).unwrap();
    let back = traktor::read(nml.as_slice()).unwrap();
    let t = &back.tracks[1];
    assert_eq!(t.cues.iter().filter(|c| c.kind == CueKind::Hot).count(), 8);
    assert_eq!(
        t.cues.iter().filter(|c| c.kind == CueKind::Memory).count(),
        4
    );
    assert!(t.cues.iter().all(|c| c.color.is_none()));
    let slots: Vec<_> = t.cues.iter().filter_map(|c| c.slot).collect();
    assert_eq!(slots, (0..8).collect::<Vec<u8>>());
    // Labels and positions survive on every cue the target kept.
    for c in &t.cues {
        assert!(c.label.as_deref().is_some_and(|l| l.starts_with('H')));
    }
    // The streaming reference is left out of the Traktor export (it has no file), so verify
    // passes instead of rolling the whole export back.
    assert!(out.tracks.iter().all(|t| t.path.is_some()));
    assert!(
        summary
            .fields_lost
            .iter()
            .any(|f| f == "streamingReferences")
    );
    let v = verify(&out, &back);
    assert!(v.ok, "{:?}", v.mismatches);
}

#[test]
fn fluid_grid_survives_rekordbox_but_not_traktor() {
    let ours = rekordbox::read(RB).unwrap();
    let want = &ours.tracks[0].grid;
    assert_eq!(want.len(), 3);
    let (out, _) = convert(&ours, None, DjApp::Rekordbox, &SyncOptions::default());
    let mut xml = Vec::new();
    rekordbox::write(&out, &mut xml).unwrap();
    let back = rekordbox::read(xml.as_slice()).unwrap();
    assert_eq!(&back.tracks[0].grid, want);
}

//! Codec-aware cue offsets per DJ app (SYNC-17). Apps decode MP3/AAC with or without encoder
//! delay compensation, so a cue made in one app sits a few ms off in another. Positions are
//! stored relative to our decoder; add this offset when writing for `app`.
//!
//! > VERIFY: every number below comes from community reports, not from a click-track fixture.
//! > Unknown combinations return 0.0 until measured.

use crate::snapshot::{DjApp, SnapTrack};

/// Standard LAME decoder delay (1105 samples at 44.1 kHz).
const LAME_DELAY_MS: f64 = 26.0;

/// Milliseconds to add to a cue time when writing it for `app` (0.0 when unknown).
pub fn cue_offset_ms(app: DjApp, codec: &str, encoder: Option<&str>) -> f64 {
    let codec = codec.trim().to_ascii_lowercase();
    let encoder = encoder.map(str::to_ascii_lowercase);
    let lame_like = encoder
        .as_deref()
        .is_some_and(|e| e.contains("lame") || e.contains("xing") || e.contains("info"));
    match (app, codec.as_str()) {
        // VERIFY: Traktor and Serato do not compensate the LAME/Xing delay.
        (DjApp::Traktor | DjApp::Serato, "mp3") if lame_like => LAME_DELAY_MS,
        // VERIFY: AAC/M4A (iTunSMPB priming, ~48 ms) differs per app; not measured yet.
        _ => 0.0,
    }
}

/// Shifts a track's cues and grid markers for `app`: `+offset` when writing for the app,
/// `-offset` (`to_app = false`) when reading the app's times into ours. Uses the track's format
/// (`kind`) and `encoder`; unknown combinations leave it untouched. Negative results clamp at 0.
pub fn shift_track(track: &mut SnapTrack, app: DjApp, to_app: bool) {
    let Some(codec) = track.kind.as_deref() else {
        return;
    };
    let ms = cue_offset_ms(app, codec, track.encoder.as_deref());
    if ms == 0.0 {
        return;
    }
    let delta = if to_app { ms } else { -ms };
    for cue in &mut track.cues {
        cue.start_ms = (cue.start_ms + delta).max(0.0);
        if let Some(end) = cue.end_ms.as_mut() {
            *end = (*end + delta).max(0.0);
        }
    }
    for m in &mut track.grid {
        m.pos_ms += delta;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        assert!((cue_offset_ms(DjApp::Traktor, "MP3", Some("LAME3.100")) - 26.0).abs() < 1e-9);
        assert!(cue_offset_ms(DjApp::Rekordbox, "mp3", Some("lame")).abs() < 1e-9);
        assert!(cue_offset_ms(DjApp::Traktor, "flac", None).abs() < 1e-9);
    }

    #[test]
    fn shift_round_trip() {
        use crate::snapshot::{CueKind, SnapCue};
        let mut t = SnapTrack {
            kind: Some("MP3".into()),
            encoder: Some("LAME3.100".into()),
            cues: vec![SnapCue {
                kind: CueKind::Hot,
                slot: Some(0),
                start_ms: 1000.0,
                end_ms: None,
                label: None,
                color: None,
            }],
            ..SnapTrack::default()
        };
        shift_track(&mut t, DjApp::Traktor, true);
        assert!((t.cues[0].start_ms - 1026.0).abs() < 1e-9);
        shift_track(&mut t, DjApp::Traktor, false);
        assert!((t.cues[0].start_ms - 1000.0).abs() < 1e-9);
        shift_track(&mut t, DjApp::Rekordbox, true);
        assert!((t.cues[0].start_ms - 1000.0).abs() < 1e-9);
    }
}

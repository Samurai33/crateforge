//! Codec-aware cue offsets per DJ app (SYNC-17). Apps decode MP3/AAC with or without encoder
//! delay compensation, so a cue made in one app sits a few ms off in another. Positions are
//! stored relative to our decoder; add this offset when writing for `app`.
//!
//! > VERIFY: every number below comes from community reports, not from a click-track fixture.
//! > Unknown combinations return 0.0 until measured.

use cf_core::snapshot::DjApp;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        assert!((cue_offset_ms(DjApp::Traktor, "MP3", Some("LAME3.100")) - 26.0).abs() < 1e-9);
        assert!(cue_offset_ms(DjApp::Rekordbox, "mp3", Some("lame")).abs() < 1e-9);
        assert!(cue_offset_ms(DjApp::Traktor, "flac", None).abs() < 1e-9);
    }
}

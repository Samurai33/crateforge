//! Serato Markers2 GEOB payload (cues, loops, colors, flip).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = cf_formats::serato::decode_markers2(data);
});

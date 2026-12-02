//! Serato BeatGrid GEOB payload and the Serato 5 tempo map.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = cf_formats::serato::decode_beatgrid(data);
    let _ = cf_formats::serato::decode_tempo_map(data);
});

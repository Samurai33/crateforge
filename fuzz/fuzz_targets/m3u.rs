//! M3U / M3U8 playlists.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = cf_formats::m3u::read(data, None);
    let _ = cf_formats::m3u::read(data, Some("C:/Music"));
});

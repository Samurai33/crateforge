//! Rekordbox XML collection.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = cf_formats::rekordbox::read(data);
});

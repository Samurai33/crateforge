//! Search query syntax (LIB-13): typed or pasted text.
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = cf_db::query::parse(s);
    }
});

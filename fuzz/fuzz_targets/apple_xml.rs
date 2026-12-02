//! Apple Music / iTunes `Library.xml` (plist).
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = cf_formats::apple::read(std::io::Cursor::new(data));
});

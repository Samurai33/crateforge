//! Our own overview waveform cache file (read back from disk, so treated as untrusted).
#![no_main]
use cf_audio::waveform::{FileStamp, decode};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = decode(data, FileStamp { size: 0, mtime_ms: 0 });
});

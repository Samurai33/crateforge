//! LIB-20 decode check (symphonia). Production wraps it in `catch_unwind` and reports a decoder
//! panic as `corrupt`, so the default panic hook is restored here: only aborts, hangs, OOM and
//! stack overflows are findings.
#![no_main]
use std::sync::Once;
use std::time::Duration;

use libfuzzer_sys::fuzz_target;

const EXT: &[&str] = &["mp3", "flac", "m4a", "ogg", "wav", "aiff"];
static INIT: Once = Once::new();

fuzz_target!(|data: &[u8]| {
    INIT.call_once(|| {
        let _ = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
    });
    let Some((&pick, body)) = data.split_first() else {
        return;
    };
    let ext = EXT[usize::from(pick) % EXT.len()];
    let path = std::env::temp_dir().join(format!("cf-fuzz-audio-{}.{ext}", std::process::id()));
    if std::fs::write(&path, body).is_err() {
        return;
    }
    let _ = cf_audio::check_file(&path, Duration::from_secs(5));
});

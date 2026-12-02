//! Tag reading (lofty, with our allocation limits), Serato GEOB tag blobs and the MP3 encoder
//! header. The first byte picks the container; the rest is the file. Panics abort (not caught in
//! the import path), so any panic here is a finding.
#![no_main]
use std::sync::Once;

use libfuzzer_sys::fuzz_target;

const EXT: &[&str] = &["mp3", "flac", "m4a", "ogg", "opus", "wav", "aiff", "wma", "aac"];
static INIT: Once = Once::new();

fuzz_target!(|data: &[u8]| {
    INIT.call_once(cf_tags::init_limits);
    let Some((&pick, body)) = data.split_first() else {
        return;
    };
    let ext = EXT[usize::from(pick) % EXT.len()];
    let path = std::env::temp_dir().join(format!("cf-fuzz-tags-{}.{ext}", std::process::id()));
    if std::fs::write(&path, body).is_err() {
        return;
    }
    let _ = cf_tags::read_tags_and_cover(&path);
    let _ = cf_tags::serato::read_serato(&path);
    let _ = cf_tags::encoder::read_mp3_encoder(&mut std::io::Cursor::new(body));
});

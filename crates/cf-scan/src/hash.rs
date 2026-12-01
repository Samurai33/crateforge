//! Content hashes for duplicate detection (DD-01, duplicates.md §3).
//!
//! Callers open the file through `fs_guard`; these functions only read from a [`File`].
//! xxh3-128 is fixed by the stack decision in CLAUDE.md (fast, non-cryptographic: it finds
//! duplicates, it is not a security boundary).

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
};

use xxhash_rust::xxh3::Xxh3;

/// Size of one sample of the partial hash.
const SAMPLE: u64 = 1024 * 1024;
const STREAM_BUF: usize = 64 * 1024;

/// xxh3-128 over three 1 MiB samples (start, middle, end). Files under 3 MiB are hashed whole,
/// so the result equals [`full_hash`] for them. `size` is the file length the caller already has
/// (a file that changed in between just yields a hash of what was read; the cache re-checks
/// size and mtime).
pub fn partial_hash(f: &mut File, size: u64) -> io::Result<[u8; 16]> {
    if size < 3 * SAMPLE {
        return Ok(full_hash(f, &|| false)?.unwrap_or_default());
    }
    let mut buf = vec![0u8; usize::try_from(SAMPLE).unwrap_or(1 << 20)];
    let mut hasher = Xxh3::new();
    for offset in [0, (size - SAMPLE) / 2, size - SAMPLE] {
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(&mut buf)?;
        hasher.update(&buf);
    }
    Ok(hasher.digest128().to_be_bytes())
}

/// xxh3-128 over the whole file, streamed. `cancelled` is checked every chunk; `None` = cancelled.
pub fn full_hash(f: &mut File, cancelled: &dyn Fn() -> bool) -> io::Result<Option<[u8; 16]>> {
    f.seek(SeekFrom::Start(0))?;
    let mut hasher = Xxh3::new();
    let mut buf = vec![0u8; STREAM_BUF];
    loop {
        if cancelled() {
            return Ok(None);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(buf.get(..n).unwrap_or_default());
    }
    Ok(Some(hasher.digest128().to_be_bytes()))
}

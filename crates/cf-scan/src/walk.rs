//! Finds audio files under an approved root (LIB-01).
//!
//! Never follows symlinks (a link inside a music folder can't drag the scan elsewhere), skips
//! hidden entries (`.Trash`, `.Spotlight-V100`, macOS resource-fork `._x.mp3` files), and returns paths
//! with their size and mtime so the importer can skip unchanged files.

use std::{path::PathBuf, time::UNIX_EPOCH};

use unicode_normalization::UnicodeNormalization;
use walkdir::WalkDir;

use crate::GuardedPath;

/// Extensions the importer reads (ARCHITECTURE.md §6).
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "aac", "mp4", "flac", "wav", "aif", "aiff", "ogg", "opus", "wma", "alac",
];

/// Deepest folder nesting we descend into.
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone)]
pub struct FoundFile {
    /// Path as the OS returned it (use this for IO).
    pub path: PathBuf,
    /// NFC-normalized, `/`-separated UTF-8 form (what the database stores; CLAUDE.md conventions).
    pub key: String,
    pub size: u64,
    /// Modification time, UTC epoch ms.
    pub mtime_ms: i64,
}

/// Walks `root` and returns every audio file. `on_progress(found)` is called as files are found;
/// returning `false` from `keep_going` stops the walk (cancellation).
pub fn find_audio(
    root: &GuardedPath,
    mut on_progress: impl FnMut(usize),
    mut keep_going: impl FnMut() -> bool,
) -> Vec<FoundFile> {
    let mut found = Vec::new();
    let walker = WalkDir::new(root.as_path())
        .follow_links(false)
        .max_depth(MAX_DEPTH)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
    for entry in walker.filter_map(Result::ok) {
        if found.len() % 256 == 0 && !keep_going() {
            break;
        }
        if !entry.file_type().is_file() || !is_audio(entry.path()) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Some(key) = path_key(entry.path()) else {
            continue;
        };
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        found.push(FoundFile {
            path: entry.into_path(),
            key,
            size: meta.len(),
            mtime_ms,
        });
        if found.len() % 100 == 0 {
            on_progress(found.len());
        }
    }
    on_progress(found.len());
    found
}

fn is_audio(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.iter().any(|a| a.eq_ignore_ascii_case(e)))
}

/// NFC + forward slashes, without Windows' verbatim prefix (`canonicalize` returns `\\?\C:\…`;
/// we store `C:/…` so paths read normally, match remap rules and stay portable). Non-UTF-8 paths
/// are skipped (they can't be stored or shown faithfully).
pub fn path_key(path: &std::path::Path) -> Option<String> {
    let s = strip_verbatim(path.to_str()?);
    Some(s.nfc().collect::<String>().replace('\\', "/"))
}

/// `\\?\C:\x` → `C:\x`, `\\?\UNC\srv\share\x` → `\\srv\share\x`; anything else unchanged.
pub fn strip_verbatim(path: &str) -> std::borrow::Cow<'_, str> {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        std::borrow::Cow::Owned(format!(r"\\{rest}"))
    } else if let Some(rest) = path
        .strip_prefix(r"\\?\")
        .filter(|r| r.as_bytes().get(1) == Some(&b':'))
    {
        std::borrow::Cow::Borrowed(rest)
    } else {
        std::borrow::Cow::Borrowed(path)
    }
}

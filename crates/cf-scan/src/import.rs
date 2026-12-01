//! Folder import pipeline (LIB-01, ARCHITECTURE.md §5):
//! walk → skip unchanged (path, size, mtime) → read tags in parallel (rayon) → write in batches,
//! one transaction each → flag missing files (only after a complete, uncancelled scan).

use std::collections::HashSet;

use cf_db::{Db, DbError, import::NewTrack};
use rayon::prelude::*;

use crate::{GuardedPath, walk};

/// Files read and written per batch (one transaction each).
const BATCH: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Scanning,
    Reading,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub found: usize,
    pub imported: usize,
    pub unchanged: usize,
    pub unreadable: usize,
    pub missing: usize,
    pub cancelled: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("database error")]
    Db(#[from] DbError),
    #[error("folder path is not valid UTF-8")]
    BadRoot,
}

/// Imports every audio file under `root` into `db`.
pub fn import_folder(
    db: &Db,
    root: &GuardedPath,
    now_ms: i64,
    progress: &(dyn Fn(Phase, usize, usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<ImportReport, ImportError> {
    let mut report = ImportReport::default();
    let found = walk::find_audio(root, |n| progress(Phase::Scanning, n, 0), || !cancelled());
    report.found = found.len();
    if cancelled() {
        report.cancelled = true;
        return Ok(report);
    }

    let mut prefix = walk::path_key(root.as_path()).ok_or(ImportError::BadRoot)?;
    if !prefix.ends_with('/') {
        prefix.push('/');
    }
    let known = db.known_files(&prefix)?;
    let present: HashSet<String> = found.iter().map(|f| f.key.clone()).collect();
    let changed: Vec<&walk::FoundFile> = found
        .iter()
        .filter(|f| {
            known.get(&f.key).is_none_or(|&(size, mtime)| {
                i64::try_from(f.size).ok() != Some(size) || f.mtime_ms != mtime
            })
        })
        .collect();
    report.unchanged = found.len() - changed.len();

    let total = changed.len();
    progress(Phase::Reading, 0, total);
    for (i, chunk) in changed.chunks(BATCH).enumerate() {
        if cancelled() {
            report.cancelled = true;
            return Ok(report);
        }
        let read: Vec<Option<NewTrack>> = chunk.par_iter().map(|f| to_new_track(f)).collect();
        report.unreadable += read.iter().filter(|r| r.is_none()).count();
        let batch: Vec<NewTrack> = read.into_iter().flatten().collect();
        report.imported += db.upsert_tracks(&batch, now_ms)?;
        progress(Phase::Reading, (i * BATCH + chunk.len()).min(total), total);
    }

    report.missing = db.mark_missing(&prefix, &present)?;
    Ok(report)
}

/// Unreadable files are skipped (counted), never fatal: one bad file must not stop an import.
fn to_new_track(f: &walk::FoundFile) -> Option<NewTrack> {
    let tags = cf_tags::read_tags(&f.path).ok()?;
    Some(NewTrack {
        path: f.key.clone(),
        file_size: i64::try_from(f.size).ok()?,
        file_mtime: f.mtime_ms,
        format: tags.format,
        duration_ms: tags.duration_ms,
        bitrate: tags.bitrate,
        sample_rate: tags.sample_rate,
        bit_depth: tags.bit_depth,
        channels: tags.channels,
        // No title tag → use the file name, as every DJ app does.
        title: tags.title.or_else(|| {
            f.path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        }),
        artist: tags.artist,
        remixer: tags.remixer,
        album: tags.album,
        album_artist: tags.album_artist,
        label: tags.label,
        genre: tags.genre,
        composer: tags.composer,
        grouping: tags.grouping,
        comment: tags.comment,
        year: tags.year,
        track_no: tags.track_no,
        disc_no: tags.disc_no,
        isrc: tags.isrc,
        bpm: tags.bpm,
        key_camelot: tags.key_camelot,
        key_open: tags.key_open,
        key_musical: tags.key_musical,
        rating: tags.rating,
    })
}

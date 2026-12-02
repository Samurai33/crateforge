//! The raw Serato analysis tags inside an audio file (docs/formats/serato.md §5.1): cue/loop
//! markers (`Markers2`), the legacy beatgrid and the Serato 5 tempo map. Only the container is
//! unwrapped here; `cf_formats::serato` decodes the payloads. Audio files are hostile input: the
//! global lofty allocation cap applies, audio is never decoded, and OGG (undocumented layout) is
//! skipped.

use std::path::Path;

use lofty::{
    config::{ParseOptions, ParsingMode},
    file::AudioFile as _,
    flac::FlacFile,
    id3::v2::{Frame, GeneralEncapsulatedObject, Id3v2Tag},
    iff::{aiff::AiffFile, wav::WavFile},
    mp4::{AtomData, AtomIdent, Mp4File},
    mpeg::MpegFile,
};

use crate::read::ReadError;

/// How one Serato tag is stored in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Blob {
    /// `ID3v2` `GEOB` frame content (MP3, AIFF, WAV).
    Geob(Vec<u8>),
    /// Base64 text with a MIME/name header (FLAC Vorbis comment, MP4 freeform atom).
    Base64(String),
}

/// The Serato tags a file carries (any may be absent).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeratoBlobs {
    pub markers2: Option<Blob>,
    pub beatgrid: Option<Blob>,
    pub tempo_map: Option<Blob>,
}

impl SeratoBlobs {
    pub fn is_empty(&self) -> bool {
        self.markers2.is_none() && self.beatgrid.is_none() && self.tempo_map.is_none()
    }
}

/// GEOB descriptions, Vorbis keys and MP4 freeform names per tag (§5.1).
const GEOB: [&str; 3] = ["Serato Markers2", "Serato BeatGrid", "Serato Tempo Map"];
const VORBIS: [&str; 3] = ["SERATO_MARKERS_V2", "SERATO_BEATGRID", "SERATO_TEMPO_MAP"];
const MP4: [&str; 2] = ["markersv2", "beatgrid"];

fn put(out: &mut SeratoBlobs, i: usize, blob: Blob) {
    // Base64 text is 4/3 of the payload; anything larger can't decode and is not kept in memory.
    let len = match &blob {
        Blob::Geob(b) => b.len(),
        Blob::Base64(t) => t.len(),
    };
    if len > cf_core::snapshot::limits::MAX_BLOB * 2 {
        return;
    }
    let slot = match i {
        0 => &mut out.markers2,
        1 => &mut out.beatgrid,
        _ => &mut out.tempo_map,
    };
    if slot.is_none() {
        *slot = Some(blob);
    }
}

fn from_id3(tag: Option<&Id3v2Tag>) -> SeratoBlobs {
    let mut out = SeratoBlobs::default();
    for frame in tag.into_iter().flatten() {
        let Frame::Binary(bin) = frame else {
            continue;
        };
        if bin.id().as_str() != "GEOB" {
            continue;
        }
        let Ok(geob) = GeneralEncapsulatedObject::parse(&bin.data, bin.flags()) else {
            continue;
        };
        if let Some(i) = geob
            .descriptor
            .as_deref()
            .and_then(|d| GEOB.iter().position(|n| *n == d))
        {
            put(&mut out, i, Blob::Geob(geob.data));
        }
    }
    out
}

/// [`read_serato`] for many files on all cores (tags only, no audio decode). `None` per file that
/// could not be read; `cancelled` is polled between files.
pub fn read_serato_many(
    paths: &[std::path::PathBuf],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Vec<Option<SeratoBlobs>> {
    use rayon::prelude::*;
    paths
        .par_iter()
        .map(|p| {
            if cancelled() {
                return None;
            }
            read_serato(p).ok()
        })
        .collect()
}

/// Reads the Serato tags of one file. A format we don't read Serato data from returns an empty
/// set; an unreadable file is an error (the caller just skips it).
pub fn read_serato(path: &Path) -> Result<SeratoBlobs, ReadError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let options = ParseOptions::new()
        .read_properties(false)
        .read_cover_art(false)
        .parsing_mode(ParsingMode::Relaxed);
    // A regular file only: a FIFO or device named `x.mp3` would block the reader forever.
    if !std::fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(ReadError::Unsupported);
    }
    let mut file = std::fs::File::open(path)?;
    let bad = |_| ReadError::Unsupported;
    Ok(match ext.as_str() {
        "flac" => {
            let f = FlacFile::read_from(&mut file, options).map_err(bad)?;
            let mut out = SeratoBlobs::default();
            if let Some(vc) = f.vorbis_comments() {
                for (i, key) in VORBIS.iter().enumerate() {
                    if let Some(v) = vc.get(key) {
                        put(&mut out, i, Blob::Base64(v.to_owned()));
                    }
                }
            }
            out
        }
        "mp3" => from_id3(
            MpegFile::read_from(&mut file, options)
                .map_err(bad)?
                .id3v2(),
        ),
        "aif" | "aiff" => from_id3(
            AiffFile::read_from(&mut file, options)
                .map_err(bad)?
                .id3v2(),
        ),
        "wav" | "wave" => from_id3(WavFile::read_from(&mut file, options).map_err(bad)?.id3v2()),
        "m4a" | "mp4" | "aac" | "alac" => {
            let f = Mp4File::read_from(&mut file, options).map_err(bad)?;
            let mut out = SeratoBlobs::default();
            if let Some(ilst) = f.ilst() {
                for (i, name) in MP4.iter().enumerate() {
                    let ident = AtomIdent::Freeform {
                        mean: "com.serato.dj".into(),
                        name: (*name).into(),
                    };
                    let text = ilst.get(&ident).and_then(|a| {
                        a.data().find_map(|d| match d {
                            AtomData::UTF8(s) => Some(s.clone()),
                            AtomData::Unknown { data, .. } => String::from_utf8(data.clone()).ok(),
                            _ => None,
                        })
                    });
                    if let Some(t) = text {
                        put(&mut out, i, Blob::Base64(t));
                    }
                }
            }
            out
        }
        _ => SeratoBlobs::default(),
    })
}

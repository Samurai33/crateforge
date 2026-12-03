//! Reads tags and audio properties from a file (LIB-01). Audio files are hostile input
//! (SECURITY.md §3): lofty runs with an allocation cap, cover art is not decoded here, and every
//! text field is length-limited before it reaches the database.

use std::path::Path;

use cf_core::key::parse_key;
use lofty::{
    config::{GlobalOptions, ParseOptions, ParsingMode},
    file::FileType,
    picture::PictureType,
    prelude::*,
    probe::Probe,
    tag::{ItemKey, Tag},
};

/// SECURITY.md §3: a single tag item may not make lofty allocate more than this.
const ALLOCATION_LIMIT: usize = 16 * 1024 * 1024;
/// Longest text we keep per field (characters).
const MAX_FIELD: usize = 512;
const MAX_COMMENT: usize = 2048;

/// Apply process-wide parser limits. Call once at startup, before any read.
pub fn init_limits() {
    lofty::config::apply_global_options(GlobalOptions::new().allocation_limit(ALLOCATION_LIMIT));
}

/// What the importer stores per file. `None` = not present in the file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub remixer: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub label: Option<String>,
    pub genre: Option<String>,
    pub composer: Option<String>,
    /// LIB-17: subtitle frame (ID3 TIT3, Vorbis/APE SUBTITLE).
    pub mix: Option<String>,
    pub producer: Option<String>,
    pub lyricist: Option<String>,
    /// Only set when the file also has a Label (Label falls back to Publisher).
    pub publisher: Option<String>,
    pub grouping: Option<String>,
    pub comment: Option<String>,
    pub year: Option<i64>,
    pub track_no: Option<i64>,
    pub disc_no: Option<i64>,
    pub isrc: Option<String>,
    pub bpm: Option<f64>,
    pub key_camelot: Option<&'static str>,
    pub key_open: Option<&'static str>,
    pub key_musical: Option<&'static str>,
    pub rating: Option<i64>,
    pub format: &'static str,
    pub duration_ms: Option<i64>,
    pub bitrate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub bit_depth: Option<i64>,
    pub channels: Option<i64>,
    /// MP3 encoder string from the Xing/LAME header (SYNC-17); `None` for other formats.
    pub encoder: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error("unsupported or unreadable audio file")]
    Unsupported,
    #[error("file could not be read")]
    Io(#[from] std::io::Error),
}

/// Reads one file. Unknown formats and corrupt tags return an error; the importer skips the file.
pub fn read_tags(path: &Path) -> Result<TrackTags, ReadError> {
    read(path, false).map(|(tags, _)| tags)
}

/// Like [`read_tags`], plus the bytes of the front cover (or the first picture), if any and at
/// most [`crate::art::MAX_PICTURE_BYTES`].
pub fn read_tags_and_cover(path: &Path) -> Result<(TrackTags, Option<Vec<u8>>), ReadError> {
    // A picture over the allocation cap fails the whole parse; the tags alone are still worth it.
    read(path, true).or_else(|_| read(path, false))
}

fn read(path: &Path, cover: bool) -> Result<(TrackTags, Option<Vec<u8>>), ReadError> {
    let mut options = ParseOptions::new()
        .read_cover_art(cover)
        .parsing_mode(ParsingMode::Relaxed);
    let probe = Probe::open(path)
        .map_err(|_| ReadError::Unsupported)?
        .guess_file_type()?;
    // Gate fuzzing: lofty 0.25.5's raw ADTS (AAC) frame scan can loop forever on a crafted
    // 60-byte file (whatever its extension, the content is sniffed). Tags of raw .aac files are
    // still read; their duration/bitrate stay unknown until analysis decodes them (M4A is MP4,
    // not affected).
    if probe.file_type() == Some(FileType::Aac) {
        options = options.read_properties(false);
    }
    let tagged = probe
        .options(options)
        .read()
        .map_err(|_| ReadError::Unsupported)?;

    let props = tagged.properties();
    let mut out = TrackTags {
        format: format_name(tagged.file_type()),
        duration_ms: i64::try_from(props.duration().as_millis())
            .ok()
            .filter(|&ms| ms > 0),
        bitrate: props
            .audio_bitrate()
            .or(props.overall_bitrate())
            .map(i64::from),
        sample_rate: props.sample_rate().map(i64::from),
        bit_depth: props.bit_depth().map(i64::from),
        channels: props.channels().map(i64::from),
        ..TrackTags::default()
    };

    if out.format == "MP3" {
        out.encoder = std::fs::File::open(path)
            .ok()
            .and_then(|mut f| crate::encoder::read_mp3_encoder(&mut f));
    }

    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    if let Some(tag) = tag {
        fill(&mut out, tag);
    }
    let picture = tag.filter(|_| cover).and_then(|t| {
        let pics = t.pictures();
        pics.iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| pics.first())
            .map(lofty::picture::Picture::data)
            .filter(|d| !d.is_empty() && d.len() <= crate::art::MAX_PICTURE_BYTES)
            .map(<[u8]>::to_vec)
    });
    Ok((out, picture))
}

fn fill(out: &mut TrackTags, tag: &Tag) {
    let text = |key: ItemKey| clean(tag.get_string(key), MAX_FIELD);
    out.title = text(ItemKey::TrackTitle);
    out.artist = text(ItemKey::TrackArtist);
    out.remixer = text(ItemKey::Remixer);
    out.album = text(ItemKey::AlbumTitle);
    out.album_artist = text(ItemKey::AlbumArtist);
    let label = text(ItemKey::Label);
    // One frame never fills two fields: Publisher is its own field only next to a real Label.
    out.publisher = label.as_ref().and_then(|_| text(ItemKey::Publisher));
    out.label = label.or_else(|| text(ItemKey::Publisher));
    out.mix = text(ItemKey::TrackSubtitle);
    out.producer = text(ItemKey::Producer);
    out.lyricist = text(ItemKey::Lyricist);
    out.genre = text(ItemKey::Genre);
    out.composer = text(ItemKey::Composer);
    out.grouping = text(ItemKey::ContentGroup);
    out.comment = clean(tag.get_string(ItemKey::Comment), MAX_COMMENT);
    out.isrc = text(ItemKey::Isrc);
    out.year = text(ItemKey::Year)
        .or_else(|| text(ItemKey::RecordingDate))
        .and_then(|y| y.get(..4)?.parse().ok())
        .filter(|y| (1000..=2999).contains(y));
    out.track_no = text(ItemKey::TrackNumber).and_then(|n| leading_number(&n));
    out.disc_no = text(ItemKey::DiscNumber).and_then(|n| leading_number(&n));
    out.bpm = text(ItemKey::Bpm)
        .or_else(|| text(ItemKey::IntegerBpm))
        .and_then(|b| b.replace(',', ".").parse::<f64>().ok())
        .filter(|b| b.is_finite() && (20.0..=400.0).contains(b))
        .map(|b| (b * 100.0).round() / 100.0);
    if let Some(key) = text(ItemKey::InitialKey).and_then(|k| parse_key(&k)) {
        out.key_camelot = Some(key.camelot);
        out.key_open = Some(key.open);
        out.key_musical = Some(key.musical);
    }
    // POPM (0..=255) or 0..=100 scales → 0..=5 stars.
    out.rating = text(ItemKey::Popularimeter)
        .and_then(|r| r.split('|').find_map(|p| p.parse::<i64>().ok()))
        .map(|r| if r > 5 { (r * 5 + 127) / 255 } else { r })
        .filter(|r| (0..=5).contains(r));
}

/// Trims, drops control characters, caps length; empty → `None`.
fn clean(value: Option<&str>, max: usize) -> Option<String> {
    let v: String = value?
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .take(max)
        .collect();
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_owned())
}

/// "3/12" → 3.
fn leading_number(s: &str) -> Option<i64> {
    let digits: String = s.trim().chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|n| (1..=9999).contains(n))
}

fn format_name(ft: lofty::file::FileType) -> &'static str {
    use lofty::file::FileType as F;
    match ft {
        F::Mpeg => "MP3",
        F::Flac => "FLAC",
        F::Mp4 => "M4A",
        F::Aiff => "AIFF",
        F::Wav => "WAV",
        F::Vorbis => "OGG",
        F::Opus => "OPUS",
        F::Ape => "APE",
        F::WavPack => "WV",
        F::Aac => "AAC",
        _ => "OTHER",
    }
}

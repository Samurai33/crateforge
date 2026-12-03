//! Traktor `collection.nml` (SYNC-03): read and write with unknown elements kept.
//!
//! The NML is hostile input (SECURITY.md §3): quick-xml events only (no DTD, no entity expansion),
//! DOCTYPE rejected, size / depth / count limits from [`cf_core::snapshot::limits`], no panics.
//! Writing with the original file round-trips every element and attribute we do not model.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::rc::Rc;

use cf_core::key::parse_key;
use cf_core::snapshot::limits::{
    MAX_CUES_PER_TRACK, MAX_DEPTH, MAX_FILE_BYTES, MAX_GRID_MARKERS, MAX_PLAYLIST_ENTRIES,
    MAX_TEXT, MAX_TRACKS,
};
use cf_core::snapshot::{CueKind, DjApp, GridMarker, SnapCue, SnapNode, SnapTrack, Snapshot};
use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer, XmlVersion};

use crate::error::{FormatError, Result};
use crate::rekordbox::Limited;
use cf_core::snapshot::limits::MAX_LISTS;

const FMT: &str = "Traktor";
/// Most attributes accepted on one element.
const MAX_ATTRS: usize = 256;
/// Most XML events buffered for one `ENTRY` while we decide how to patch it.
const MAX_ENTRY_EVENTS: usize = 16 * 1024;
/// Most XML events buffered for one kept smartlist subtree.
const MAX_SMART_EVENTS: usize = 256 * 1024;
/// Volume name used when a mac path is on the boot volume (the real name is not in our data).
/// VERIFY: Traktor writes the boot volume's display name; on write we reuse the original's key
/// > whenever the snapshot track carries it as `external_id`.
const BOOT_VOLUME: &str = "Macintosh HD";
/// First directory components that mean "this is the macOS boot volume" (VERIFY on a mac).
const BOOT_DIRS: [&str; 8] = [
    "Users",
    "Applications",
    "Library",
    "System",
    "private",
    "opt",
    "usr",
    "Volumes",
];

/// `MUSICAL_KEY VALUE` index to musical name: 0..12 major C..B, 12..24 minor C..B (chromatic,
/// flats for black keys). > VERIFY order against a Traktor-analysed file (docs/formats §Traktor).
pub const KEY_NAMES: [&str; 24] = [
    "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B", "Cm", "Dbm", "Dm", "Ebm",
    "Em", "Fm", "Gbm", "Gm", "Abm", "Am", "Bbm", "Bm",
];

/// Traktor track colors `COLOR` 1..=7 as RGB (index 0 = color 1). > VERIFY: red, orange, yellow,
/// green, blue, violet, magenta; exact RGB values are our own approximation.
const COLORS: [u32; 7] = [
    0xFF_00_00, 0xFF_80_00, 0xFF_FF_00, 0x00_C8_00, 0x00_80_FF, 0x80_40_FF, 0xFF_00_C0,
];

fn invalid() -> FormatError {
    FormatError::Invalid(FMT)
}

fn bad<E>(_: E) -> FormatError {
    invalid()
}

// ---------------------------------------------------------------------------------------------
// Event source with the shared limits
// ---------------------------------------------------------------------------------------------

struct Source<R: BufRead> {
    reader: Reader<Limited<R>>,
    /// Set by the byte-limited reader when the file exceeded `MAX_FILE_BYTES`.
    hit: Rc<Cell<bool>>,
    buf: Vec<u8>,
    depth: usize,
}

impl<R: BufRead> Source<R> {
    fn new(r: R) -> Self {
        let hit = Rc::new(Cell::new(false));
        Self {
            reader: Reader::from_reader(Limited::new(r, MAX_FILE_BYTES, Rc::clone(&hit))),
            hit,
            buf: Vec::new(),
            depth: 0,
        }
    }

    fn next(&mut self) -> Result<Event<'static>> {
        self.buf.clear();
        let ev = match self.reader.read_event_into(&mut self.buf) {
            Ok(ev) => ev,
            Err(_) if self.hit.get() => return Err(FormatError::TooLarge),
            Err(e) => return Err(bad(e)),
        };
        if self.reader.buffer_position() > MAX_FILE_BYTES {
            return Err(FormatError::TooLarge);
        }
        match &ev {
            Event::DocType(_) => return Err(FormatError::Doctype),
            Event::Start(_) => {
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(FormatError::TooDeep);
                }
            }
            Event::End(_) => self.depth = self.depth.saturating_sub(1),
            _ => {}
        }
        Ok(ev.into_owned())
    }
}

/// Reads events of the element whose `Start` was just consumed, until its `End`; pushes them
/// (including the final `End`) onto `out`.
fn collect_subtree<R: BufRead>(
    src: &mut Source<R>,
    out: &mut Vec<Event<'static>>,
    cap: usize,
) -> Result<()> {
    let mut d = 1usize;
    while d > 0 {
        let ev = src.next()?;
        match &ev {
            Event::Start(_) => d += 1,
            Event::End(_) => d -= 1,
            Event::Eof => return Err(invalid()),
            _ => {}
        }
        out.push(ev);
        if out.len() > cap {
            return Err(FormatError::TooMany);
        }
    }
    Ok(())
}

fn skip_subtree<R: BufRead>(src: &mut Source<R>) -> Result<()> {
    let mut d = 1usize;
    while d > 0 {
        match src.next()? {
            Event::Start(_) => d += 1,
            Event::End(_) => d -= 1,
            Event::Eof => return Err(invalid()),
            _ => {}
        }
    }
    Ok(())
}

fn trunc(s: &str) -> String {
    if s.len() <= MAX_TEXT {
        return s.to_owned();
    }
    let mut n = MAX_TEXT;
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    s.get(..n).unwrap_or("").to_owned()
}

fn attrs(e: &BytesStart<'_>) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(bad)?;
        if out.len() >= MAX_ATTRS {
            return Err(FormatError::TooMany);
        }
        let k = a.key.as_ref().to_owned();
        let v = a.normalized_value(XmlVersion::Implicit1_0).map_err(bad)?;
        out.push((k, trunc(&v)));
    }
    Ok(out)
}

fn get<'a>(a: &'a [(String, String)], k: &str) -> Option<&'a str> {
    a.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

fn elem_name(e: &BytesStart<'_>) -> String {
    e.name().as_ref().to_owned()
}

fn end_name(e: &BytesEnd<'_>) -> String {
    e.name().as_ref().to_owned()
}

fn parse_f64(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

// The range check above the cast makes it lossless for our purposes (|v| < 9e15).
#[allow(clippy::cast_possible_truncation)]
fn round_i64(v: f64) -> Option<i64> {
    (v.is_finite() && v.abs() < 9.0e15).then(|| v.round() as i64)
}

// ---------------------------------------------------------------------------------------------
// Dates (proleptic Gregorian, days since 1970-01-01)
// ---------------------------------------------------------------------------------------------

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY/M/D` to UTC epoch ms (midnight).
fn parse_date_ms(s: &str) -> Option<i64> {
    let mut it = s.trim().split('/');
    let y: i64 = it.next()?.trim().parse().ok()?;
    let m: i64 = it.next()?.trim().parse().ok()?;
    let d: i64 = it.next()?.trim().parse().ok()?;
    if it.next().is_some() || !(1900..=2200).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    if !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d) * 86_400_000)
}

fn format_date(ms: i64) -> String {
    let (y, m, d) = civil_from_days(ms.div_euclid(86_400_000));
    format!("{y}/{m}/{d}")
}

// ---------------------------------------------------------------------------------------------
// Locations
// ---------------------------------------------------------------------------------------------

/// `"<VOLUME><DIR><FILE>"`, exactly as Traktor builds `PRIMARYKEY KEY`.
pub fn location_key(volume: &str, dir: &str, file: &str) -> String {
    format!("{volume}{dir}{file}")
}

fn split_dir(dir: &str) -> Option<Vec<&str>> {
    let mut parts = Vec::new();
    for p in dir.split("/:") {
        if p.is_empty() {
            continue;
        }
        if p == ".." || p == "." || p.contains(['\0', '/', '\\']) {
            return None;
        }
        parts.push(p);
    }
    Some(parts)
}

fn is_drive(volume: &str) -> bool {
    let b = volume.as_bytes();
    b.len() == 2 && b.first().is_some_and(u8::is_ascii_alphabetic) && b.get(1) == Some(&b':')
}

/// Absolute forward-slash path for a Traktor location. Windows: `VOLUME="C:"` gives
/// `C:/dir/file`. macOS: boot volume gives `/dir/file`, any other volume `/Volumes/<vol>/...`.
/// VERIFY: the boot volume is detected by the first directory component (`Users`,
/// `Applications`...), since the NML does not say which volume is the boot one.
/// `None` for names that could escape (`..`, separators, NUL).
pub fn path_from_location(volume: &str, dir: &str, file: &str) -> Option<String> {
    if file.is_empty() || file.contains(['\0', '/', '\\']) || volume.contains('\0') {
        return None;
    }
    let parts = split_dir(dir)?;
    let mut out = String::new();
    if is_drive(volume) {
        out.push_str(volume);
        out.push('/');
    } else if parts.first().is_some_and(|p| BOOT_DIRS.contains(p)) {
        out.push('/');
    } else {
        if volume.is_empty() || volume.contains(['/', '\\']) || volume == ".." || volume == "." {
            return None;
        }
        out.push_str("/Volumes/");
        out.push_str(volume);
        out.push('/');
    }
    for p in parts {
        out.push_str(p);
        out.push('/');
    }
    out.push_str(file);
    Some(out)
}

/// Inverse of [`path_from_location`]: `(VOLUME, DIR, FILE)`.
pub fn location_from_path(path: &str) -> (String, String, String) {
    let b = path.as_bytes();
    let (volume, rest) = if b.first().is_some_and(u8::is_ascii_alphabetic)
        && b.get(1) == Some(&b':')
        && b.get(2).is_none_or(|c| *c == b'/' || *c == b'\\')
    {
        (
            path.get(..2).unwrap_or("").to_owned(),
            path.get(2..).unwrap_or(""),
        )
    } else if let Some(r) = path.strip_prefix("/Volumes/") {
        match r.split_once('/') {
            Some((v, rest)) => (v.to_owned(), rest),
            None => (r.to_owned(), ""),
        }
    } else if path.starts_with('/') {
        (BOOT_VOLUME.to_owned(), path)
    } else {
        (String::new(), path)
    };
    let mut comps: Vec<&str> = rest.split(['/', '\\']).filter(|c| !c.is_empty()).collect();
    let file = comps.pop().unwrap_or("").to_owned();
    let mut dir = String::from("/:");
    for c in comps {
        dir.push_str(c);
        dir.push_str("/:");
    }
    (volume, dir, file)
}

fn loc_attrs(a: &[(String, String)]) -> (String, String, String) {
    let g = |k| get(a, k).unwrap_or("").to_owned();
    (g("VOLUME"), g("DIR"), g("FILE"))
}

// ---------------------------------------------------------------------------------------------
// Read
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct TrackBuild {
    track: SnapTrack,
    loc: Option<(String, String, String)>,
    grid_pos: Vec<f64>,
    bpm: Option<f64>,
    info_key: Option<String>,
    musical_key: Option<String>,
}

enum Kind {
    Root,
    Folder,
    Playlist,
    Smart,
}

struct Frame {
    kind: Kind,
    name: String,
    children: Vec<SnapNode>,
    entries: Vec<String>,
}

#[derive(Default)]
struct Reading {
    snap: Snapshot,
    cur: Option<TrackBuild>,
    frames: Vec<Frame>,
    pl_entries: usize,
    node_count: usize,
}

impl Reading {
    fn open(&mut self, path: &[String], n: &str, e: &BytesStart<'_>) -> Result<()> {
        let parent = path.last().map(String::as_str);
        if path.is_empty() {
            if n != "NML" {
                return Err(invalid());
            }
            let a = attrs(e)?;
            self.snap.version = get(&a, "VERSION").map(str::to_owned);
            return Ok(());
        }
        match (parent, n) {
            (Some("COLLECTION"), "ENTRY") => {
                if self.snap.tracks.len() >= MAX_TRACKS {
                    return Err(FormatError::TooMany);
                }
                let a = attrs(e)?;
                let mut b = TrackBuild::default();
                b.track.title = get(&a, "TITLE").map(str::to_owned);
                b.track.artist = get(&a, "ARTIST").map(str::to_owned);
                self.cur = Some(b);
            }
            (Some("ENTRY"), _) if self.cur.is_some() => {
                let a = attrs(e)?;
                if let Some(b) = self.cur.as_mut() {
                    child(b, n, &a)?;
                }
            }
            (Some("PLAYLISTS" | "SUBNODES"), "NODE") => {
                self.node_count += 1;
                if self.node_count > MAX_LISTS {
                    return Err(FormatError::TooMany);
                }
                let a = attrs(e)?;
                let name = get(&a, "NAME").unwrap_or("").to_owned();
                let kind = match get(&a, "TYPE") {
                    Some("FOLDER") if name == "$ROOT" && self.frames.is_empty() => Kind::Root,
                    Some("FOLDER") => Kind::Folder,
                    Some("PLAYLIST") => Kind::Playlist,
                    _ => Kind::Smart,
                };
                self.frames.push(Frame {
                    kind,
                    name,
                    children: Vec::new(),
                    entries: Vec::new(),
                });
            }
            (Some("ENTRY"), "PRIMARYKEY")
                if path.len() >= 2
                    && path.get(path.len() - 2).map(String::as_str) == Some("PLAYLIST") =>
            {
                let a = attrs(e)?;
                if get(&a, "TYPE").is_some_and(|t| t != "TRACK") {
                    return Ok(());
                }
                if let (Some(f), Some(k)) = (self.frames.last_mut(), get(&a, "KEY"))
                    && matches!(f.kind, Kind::Playlist)
                    && !k.is_empty()
                {
                    self.pl_entries += 1;
                    if self.pl_entries > MAX_PLAYLIST_ENTRIES {
                        return Err(FormatError::TooMany);
                    }
                    f.entries.push(k.to_owned());
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn close(&mut self, parent: Option<&str>, n: &str) {
        match (parent, n) {
            (Some("COLLECTION"), "ENTRY") => {
                if let Some(t) = self.cur.take().and_then(finish) {
                    self.snap.tracks.push(t);
                }
            }
            (Some("PLAYLISTS" | "SUBNODES"), "NODE") => {
                let Some(f) = self.frames.pop() else { return };
                let nodes = match f.kind {
                    Kind::Root => f.children,
                    Kind::Folder => vec![SnapNode::Folder {
                        name: f.name,
                        children: f.children,
                    }],
                    Kind::Playlist => vec![SnapNode::Playlist {
                        name: f.name,
                        entries: f.entries,
                    }],
                    // > NOTE: smartlists are not read (rules do not map 1:1); `write` keeps them.
                    Kind::Smart => Vec::new(),
                };
                match self.frames.last_mut() {
                    Some(p) => p.children.extend(nodes),
                    None => self.snap.playlists.extend(nodes),
                }
            }
            _ => {}
        }
    }
}

fn child(b: &mut TrackBuild, n: &str, a: &[(String, String)]) -> Result<()> {
    let t = &mut b.track;
    match n {
        "LOCATION" => b.loc = Some(loc_attrs(a)),
        "ALBUM" => {
            t.album = get(a, "TITLE").map(str::to_owned);
            t.track_no = get(a, "TRACK").and_then(|v| v.trim().parse().ok());
        }
        "INFO" => {
            // BITRATE is bits per second; we keep kbps.
            t.bitrate = get(a, "BITRATE")
                .and_then(|v| v.trim().parse::<i32>().ok())
                .map(|v| v / 1000);
            t.genre = get(a, "GENRE").map(str::to_owned);
            t.label = get(a, "LABEL").map(str::to_owned);
            t.comment = get(a, "COMMENT").map(str::to_owned);
            t.mix = get(a, "MIX").map(str::to_owned);
            t.producer = get(a, "PRODUCER").map(str::to_owned);
            // Traktor's "Comment 2" column is the free-text `RATING` attribute (stars are `RANKING`).
            t.comment2 = get(a, "RATING").map(str::to_owned);
            b.info_key = get(a, "KEY").map(str::to_owned);
            let secs = get(a, "PLAYTIME_FLOAT")
                .and_then(parse_f64)
                .filter(|v| *v > 0.0)
                .or_else(|| get(a, "PLAYTIME").and_then(parse_f64));
            t.duration_ms = secs
                .filter(|s| (0.0..1.0e7).contains(s))
                .map(|s| s * 1000.0);
            t.rating = get(a, "RANKING")
                .and_then(|v| v.trim().parse::<u16>().ok())
                .and_then(|v| u8::try_from(((v + 25) / 51).min(5)).ok());
            t.date_added_ms = get(a, "IMPORT_DATE").and_then(parse_date_ms);
            t.color = get(a, "COLOR")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .and_then(|c| c.checked_sub(1))
                .and_then(|i| COLORS.get(i).copied());
            t.play_count = get(a, "PLAYCOUNT").and_then(|v| v.trim().parse().ok());
            t.year = get(a, "RELEASE_DATE")
                .and_then(|v| v.split('/').next())
                .and_then(|y| y.trim().parse::<i32>().ok())
                .filter(|y| (1000..=3000).contains(y));
            // FILESIZE is in KiB.
            t.file_size = get(a, "FILESIZE")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .and_then(|v| v.checked_mul(1024));
        }
        "TEMPO" => b.bpm = get(a, "BPM").and_then(parse_f64).filter(|v| *v > 0.0),
        "MUSICAL_KEY" => {
            b.musical_key = get(a, "VALUE")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .and_then(|i| KEY_NAMES.get(i))
                .map(|k| (*k).to_owned());
        }
        "CUE_V2" => cue(b, a)?,
        _ => {}
    }
    Ok(())
}

fn cue(b: &mut TrackBuild, a: &[(String, String)]) -> Result<()> {
    let Some(start) = get(a, "START")
        .and_then(parse_f64)
        .filter(|v| *v >= 0.0 && *v < 1.0e10)
    else {
        return Ok(());
    };
    let ty: i32 = get(a, "TYPE")
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    if ty == 4 {
        if b.grid_pos.len() >= MAX_GRID_MARKERS {
            return Err(FormatError::TooMany);
        }
        b.grid_pos.push(start);
        return Ok(());
    }
    if b.track.cues.len() >= MAX_CUES_PER_TRACK {
        return Err(FormatError::TooMany);
    }
    let hot: Option<u8> = get(a, "HOTCUE")
        .and_then(|v| v.trim().parse::<i32>().ok())
        .and_then(|v| u8::try_from(v).ok());
    let len = get(a, "LEN")
        .and_then(parse_f64)
        .filter(|v| *v > 0.0 && *v < 1.0e10);
    let label = get(a, "NAME")
        .filter(|n| !n.is_empty() && *n != "n.a.")
        .map(str::to_owned);
    let (kind, slot, end_ms) = match ty {
        0 => match hot {
            Some(s) => (CueKind::Hot, Some(s), None),
            None => (CueKind::Memory, None, None),
        },
        1 => (CueKind::FadeIn, None, None),
        2 => (CueKind::FadeOut, None, None),
        3 => (CueKind::Load, None, None),
        5 => (CueKind::Loop, hot, len.map(|l| start + l)),
        _ => return Ok(()),
    };
    b.track.cues.push(SnapCue {
        kind,
        slot,
        start_ms: start,
        end_ms,
        label,
        color: None,
    });
    Ok(())
}

fn finish(b: TrackBuild) -> Option<SnapTrack> {
    let (vol, dir, file) = b.loc?;
    let mut track = b.track;
    track.external_id = location_key(&vol, &dir, &file);
    track.path = path_from_location(&vol, &dir, &file);
    track.key = b.musical_key.or(b.info_key);
    if let Some(bpm) = b.bpm {
        track.bpm = Some(bpm);
        track.grid = b
            .grid_pos
            .into_iter()
            .map(|pos_ms| GridMarker {
                pos_ms,
                bpm,
                beat_in_bar: 1,
            })
            .collect();
    }
    Some(track)
}

/// Reads a `collection.nml`. `app` is `Traktor`, `version` the NML `VERSION`.
pub fn read(r: impl BufRead) -> Result<Snapshot> {
    let mut src = Source::new(r);
    let mut st = Reading {
        snap: Snapshot {
            app: Some(DjApp::Traktor),
            ..Snapshot::default()
        },
        ..Reading::default()
    };
    let mut path: Vec<String> = Vec::new();
    let mut seen_root = false;
    loop {
        match src.next()? {
            Event::Eof => break,
            Event::Start(e) => {
                let n = elem_name(&e);
                st.open(&path, &n, &e)?;
                seen_root = true;
                path.push(n);
            }
            Event::Empty(e) => {
                let n = elem_name(&e);
                st.open(&path, &n, &e)?;
                seen_root = true;
                st.close(path.last().map(String::as_str), &n);
            }
            Event::End(e) => {
                path.pop();
                st.close(path.last().map(String::as_str), &end_name(&e));
            }
            _ => {}
        }
    }
    if !seen_root {
        return Err(invalid());
    }
    Ok(st.snap)
}

// ---------------------------------------------------------------------------------------------
// Write: attribute patches
// ---------------------------------------------------------------------------------------------

type Patch = Vec<(&'static str, String)>;

#[derive(Default)]
struct TrackPatches {
    entry: Patch,
    album: Patch,
    info: Patch,
    tempo: Patch,
    key: Patch,
    cues: Vec<Patch>,
}

/// Drops characters XML 1.0 cannot carry.
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| {
            (!c.is_control() || matches!(c, '\t' | '\n' | '\r'))
                && !matches!(c, '\u{FFFE}' | '\u{FFFF}')
        })
        .collect()
}

fn nearest_color(rgb: u32) -> usize {
    let ch = |v: u32, s: u32| i64::from((v >> s) & 0xFF);
    COLORS
        .iter()
        .enumerate()
        .min_by_key(|(_, c)| {
            let (dr, dg, db) = (
                ch(rgb, 16) - ch(**c, 16),
                ch(rgb, 8) - ch(**c, 8),
                ch(rgb, 0) - ch(**c, 0),
            );
            dr * dr + dg * dg + db * db
        })
        .map_or(0, |(i, _)| i + 1)
}

fn key_index(key: &str) -> Option<(usize, &'static str)> {
    let k = parse_key(key)?;
    let i = KEY_NAMES
        .iter()
        .position(|n| parse_key(n).is_some_and(|x| x.camelot == k.camelot))?;
    Some((i, k.open))
}

fn patches(t: &SnapTrack) -> TrackPatches {
    let mut p = TrackPatches::default();
    if let Some(v) = &t.title {
        p.entry.push(("TITLE", clean(v)));
    }
    if let Some(v) = &t.artist {
        p.entry.push(("ARTIST", clean(v)));
    }
    if let Some(v) = &t.album {
        p.album.push(("TITLE", clean(v)));
    }
    if let Some(v) = t.track_no {
        p.album.push(("TRACK", v.to_string()));
    }
    if let Some(v) = t.bitrate.and_then(|b| b.checked_mul(1000)) {
        p.info.push(("BITRATE", v.to_string()));
    }
    for (k, v) in [
        ("GENRE", &t.genre),
        ("LABEL", &t.label),
        ("COMMENT", &t.comment),
        ("MIX", &t.mix),
        ("PRODUCER", &t.producer),
        ("RATING", &t.comment2),
    ] {
        if let Some(v) = v {
            p.info.push((k, clean(v)));
        }
    }
    if let Some(ms) = t.duration_ms.filter(|m| m.is_finite() && *m >= 0.0) {
        if let Some(s) = round_i64(ms / 1000.0) {
            p.info.push(("PLAYTIME", s.to_string()));
        }
        p.info
            .push(("PLAYTIME_FLOAT", format!("{:.6}", ms / 1000.0)));
    }
    if let Some(r) = t.rating {
        p.info
            .push(("RANKING", (u16::from(r.min(5)) * 51).to_string()));
    }
    if let Some(ms) = t.date_added_ms {
        p.info.push(("IMPORT_DATE", format_date(ms)));
    }
    if let Some(c) = t.color {
        p.info.push(("COLOR", nearest_color(c).to_string()));
    }
    if let Some(c) = t.play_count {
        p.info.push(("PLAYCOUNT", c.to_string()));
    }
    if let Some((i, open)) = t.key.as_deref().and_then(key_index) {
        p.info.push(("KEY", open.to_owned()));
        p.key.push(("VALUE", i.to_string()));
    }
    if let Some(b) = t.bpm.filter(|b| b.is_finite() && *b > 0.0) {
        p.tempo.push(("BPM", format!("{b:.6}")));
    }
    let name = |c: &SnapCue| clean(c.label.as_deref().unwrap_or("n.a."));
    for c in t.cues.iter().take(MAX_CUES_PER_TRACK) {
        let (ty, hot) = match c.kind {
            CueKind::Hot => (0, c.slot.filter(|s| *s < 8).map_or(-1, i32::from)),
            CueKind::Memory => (0, -1),
            CueKind::FadeIn => (1, -1),
            CueKind::FadeOut => (2, -1),
            CueKind::Load => (3, -1),
            CueKind::Loop => (5, c.slot.filter(|s| *s < 8).map_or(-1, i32::from)),
        };
        let len = c.end_ms.map_or(0.0, |e| (e - c.start_ms).max(0.0));
        p.cues.push(vec![
            ("NAME", name(c)),
            ("DISPL_ORDER", "0".to_owned()),
            ("TYPE", ty.to_string()),
            ("START", format!("{:.6}", c.start_ms)),
            ("LEN", format!("{len:.6}")),
            ("REPEATS", "-1".to_owned()),
            ("HOTCUE", hot.to_string()),
        ]);
    }
    // > VERIFY: Traktor writes the grid anchor as CUE_V2 TYPE 4 NAME "AutoGrid" HOTCUE 0.
    for g in t.grid.iter().take(MAX_GRID_MARKERS) {
        p.cues.push(vec![
            ("NAME", "AutoGrid".to_owned()),
            ("DISPL_ORDER", "0".to_owned()),
            ("TYPE", "4".to_owned()),
            ("START", format!("{:.6}", g.pos_ms)),
            ("LEN", "0.000000".to_owned()),
            ("REPEATS", "-1".to_owned()),
            ("HOTCUE", "0".to_owned()),
        ]);
    }
    p
}

/// `orig` with the patched attributes replaced in place (everything else kept verbatim), unseen
/// patch attributes appended.
fn patched(
    name: &str,
    orig: Option<&BytesStart<'_>>,
    patch: &Patch,
) -> Result<BytesStart<'static>> {
    let mut out = BytesStart::new(name.to_owned());
    let mut used: Vec<&str> = Vec::new();
    if let Some(o) = orig {
        for a in o.attributes() {
            let a = a.map_err(bad)?;
            match patch.iter().find(|(k, _)| **k == *a.key.as_ref()) {
                Some((k, v)) => {
                    used.push(k);
                    out.push_attribute((*k, v.as_str()));
                }
                None => out.push_attribute(a),
            }
        }
    }
    for (k, v) in patch {
        if !used.contains(k) {
            out.push_attribute((*k, v.as_str()));
        }
    }
    Ok(out)
}

fn put<W: Write>(w: &mut Writer<W>, ev: Event<'_>) -> Result<()> {
    w.write_event(ev)?;
    Ok(())
}

fn put_empty<W: Write>(w: &mut Writer<W>, name: &str, patch: &Patch) -> Result<()> {
    put(w, Event::Empty(patched(name, None, patch)?))
}

fn write_new_entry<W: Write>(w: &mut Writer<W>, t: &SnapTrack, path: &str) -> Result<()> {
    let p = patches(t);
    let (vol, dir, file) = location_from_path(path);
    put(w, Event::Start(patched("ENTRY", None, &p.entry)?))?;
    put_empty(
        w,
        "LOCATION",
        &vec![
            ("DIR", clean(&dir)),
            ("FILE", clean(&file)),
            ("VOLUME", clean(&vol)),
        ],
    )?;
    for (n, patch) in [
        ("ALBUM", &p.album),
        ("INFO", &p.info),
        ("TEMPO", &p.tempo),
        ("MUSICAL_KEY", &p.key),
    ] {
        if !patch.is_empty() {
            put_empty(w, n, patch)?;
        }
    }
    for c in &p.cues {
        put_empty(w, "CUE_V2", c)?;
    }
    put(w, Event::End(BytesEnd::new("ENTRY")))
}

fn child_patch<'p>(n: &str, p: &'p TrackPatches) -> Option<(&'static str, &'p Patch)> {
    match n {
        "ALBUM" => Some(("ALBUM", &p.album)),
        "INFO" => Some(("INFO", &p.info)),
        "TEMPO" => Some(("TEMPO", &p.tempo)),
        "MUSICAL_KEY" => Some(("MUSICAL_KEY", &p.key)),
        _ => None,
    }
}

/// `LOCATION` with DIR/FILE/VOLUME replaced by `new` = `(VOLUME, DIR, FILE)`; `VOLUMEID` is
/// dropped when the volume changed, every other attribute is kept.
fn relocated_location(
    orig: &BytesStart<'_>,
    new: &(String, String, String),
) -> Result<BytesStart<'static>> {
    let same_volume = loc_attrs(&attrs(orig)?).0 == new.0;
    let fields: [(&'static str, &String); 3] =
        [("DIR", &new.1), ("FILE", &new.2), ("VOLUME", &new.0)];
    let mut out = BytesStart::new("LOCATION");
    let mut seen = [false; 3];
    for a in orig.attributes() {
        let a = a.map_err(bad)?;
        let key = a.key.as_ref();
        if key == "VOLUMEID" && !same_volume {
            continue;
        }
        match fields.iter().position(|(k, _)| *k == key) {
            Some(i) => {
                if let (Some(slot), Some((k, v))) = (seen.get_mut(i), fields.get(i)) {
                    *slot = true;
                    out.push_attribute((*k, clean(v).as_str()));
                }
            }
            None => out.push_attribute(a),
        }
    }
    for (i, (k, v)) in fields.iter().enumerate() {
        if !seen.get(i).copied().unwrap_or(true) {
            out.push_attribute((*k, clean(v).as_str()));
        }
    }
    Ok(out)
}

#[allow(clippy::many_single_char_names)] // short conventional names (w, t, p, e) read best here
/// Re-emits a buffered original `ENTRY`: known attributes patched, unknown children kept,
/// `CUE_V2` children replaced by ours.
fn write_patched_entry<W: Write>(
    w: &mut Writer<W>,
    events: Vec<Event<'static>>,
    t: &SnapTrack,
    reloc: Option<&(String, String, String)>,
) -> Result<()> {
    let p = patches(t);
    let mut depth = 0usize;
    let mut skip = 0usize;
    let mut seen: Vec<&'static str> = Vec::new();
    for ev in events {
        if skip > 0 {
            match ev {
                Event::Start(_) => skip += 1,
                Event::End(_) => skip -= 1,
                _ => {}
            }
            continue;
        }
        match ev {
            Event::Start(e) if depth == 0 => {
                put(w, Event::Start(patched("ENTRY", Some(&e), &p.entry)?))?;
                depth = 1;
            }
            Event::Start(e) => {
                let n = elem_name(&e);
                if depth == 1 && n == "CUE_V2" {
                    skip = 1;
                    continue;
                }
                if depth == 1
                    && n == "LOCATION"
                    && let Some(r) = reloc
                {
                    put(w, Event::Start(relocated_location(&e, r)?))?;
                    depth += 1;
                    continue;
                }
                match child_patch(&n, &p).filter(|_| depth == 1) {
                    Some((k, patch)) => {
                        seen.push(k);
                        put(w, Event::Start(patched(&n, Some(&e), patch)?))?;
                    }
                    None => put(w, Event::Start(e))?,
                }
                depth += 1;
            }
            Event::Empty(e) => {
                let n = elem_name(&e);
                if depth == 1 && n == "CUE_V2" {
                    continue;
                }
                if depth == 1
                    && n == "LOCATION"
                    && let Some(r) = reloc
                {
                    put(w, Event::Empty(relocated_location(&e, r)?))?;
                    continue;
                }
                match child_patch(&n, &p).filter(|_| depth == 1) {
                    Some((k, patch)) => {
                        seen.push(k);
                        put(w, Event::Empty(patched(&n, Some(&e), patch)?))?;
                    }
                    None => put(w, Event::Empty(e))?,
                }
            }
            Event::End(e) => {
                if depth <= 1 {
                    for (n, patch) in [
                        ("ALBUM", &p.album),
                        ("INFO", &p.info),
                        ("TEMPO", &p.tempo),
                        ("MUSICAL_KEY", &p.key),
                    ] {
                        if !patch.is_empty() && !seen.contains(&n) {
                            put_empty(w, n, patch)?;
                        }
                    }
                    for c in &p.cues {
                        put_empty(w, "CUE_V2", c)?;
                    }
                    put(w, Event::End(e))?;
                    depth = 0;
                } else {
                    depth -= 1;
                    put(w, Event::End(e))?;
                }
            }
            other => put(w, other)?,
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Write: playlists
// ---------------------------------------------------------------------------------------------

struct Smart {
    path: Vec<String>,
    events: Vec<Event<'static>>,
    emitted: Cell<bool>,
}

fn fnv128_hex(parts: &[&str]) -> String {
    let mut h: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    for p in parts {
        for b in p.bytes().chain([0u8]) {
            h ^= u128::from(b);
            h = h.wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013B);
        }
    }
    format!("{h:032x}")
}

fn folder_paths(nodes: &[SnapNode], path: &mut Vec<String>, out: &mut HashSet<Vec<String>>) {
    for n in nodes {
        if let SnapNode::Folder { name, children } = n {
            path.push(name.clone());
            out.insert(path.clone());
            folder_paths(children, path, out);
            path.pop();
        }
    }
}

fn emit_subnodes<W: Write>(
    w: &mut Writer<W>,
    nodes: &[SnapNode],
    path: &mut Vec<String>,
    keys: &HashMap<&str, String>,
    smart: &[Smart],
) -> Result<()> {
    if path.len() > MAX_DEPTH {
        return Err(FormatError::TooDeep);
    }
    let extra: Vec<&Smart> = smart
        .iter()
        .filter(|s| !s.emitted.get() && s.path == *path)
        .collect();
    let mut sub = BytesStart::new("SUBNODES");
    sub.push_attribute(("COUNT", (nodes.len() + extra.len()).to_string().as_str()));
    put(w, Event::Start(sub))?;
    for n in nodes {
        match n {
            SnapNode::Folder { name, children } => {
                let mut e = BytesStart::new("NODE");
                e.push_attribute(("TYPE", "FOLDER"));
                e.push_attribute(("NAME", clean(name).as_str()));
                put(w, Event::Start(e))?;
                path.push(name.clone());
                emit_subnodes(w, children, path, keys, smart)?;
                path.pop();
                put(w, Event::End(BytesEnd::new("NODE")))?;
            }
            SnapNode::Playlist { name, entries } => {
                let ks: Vec<&String> = entries
                    .iter()
                    .filter_map(|e| keys.get(e.as_str()))
                    .collect();
                let mut e = BytesStart::new("NODE");
                e.push_attribute(("TYPE", "PLAYLIST"));
                e.push_attribute(("NAME", clean(name).as_str()));
                put(w, Event::Start(e))?;
                let mut parts: Vec<&str> = path.iter().map(String::as_str).collect();
                parts.push(name);
                let mut pl = BytesStart::new("PLAYLIST");
                pl.push_attribute(("ENTRIES", ks.len().to_string().as_str()));
                pl.push_attribute(("TYPE", "LIST"));
                pl.push_attribute(("UUID", fnv128_hex(&parts).as_str()));
                put(w, Event::Start(pl))?;
                for k in ks {
                    put(w, Event::Start(BytesStart::new("ENTRY")))?;
                    let mut pk = BytesStart::new("PRIMARYKEY");
                    pk.push_attribute(("TYPE", "TRACK"));
                    pk.push_attribute(("KEY", clean(k).as_str()));
                    put(w, Event::Empty(pk))?;
                    put(w, Event::End(BytesEnd::new("ENTRY")))?;
                }
                put(w, Event::End(BytesEnd::new("PLAYLIST")))?;
                put(w, Event::End(BytesEnd::new("NODE")))?;
            }
        }
    }
    for s in extra {
        s.emitted.set(true);
        for ev in &s.events {
            put(w, ev.clone())?;
        }
    }
    put(w, Event::End(BytesEnd::new("SUBNODES")))
}

fn emit_playlists<W: Write>(
    w: &mut Writer<W>,
    snap: &Snapshot,
    keys: &HashMap<&str, String>,
    smart: &[Smart],
) -> Result<()> {
    put(w, Event::Start(BytesStart::new("PLAYLISTS")))?;
    let mut root = BytesStart::new("NODE");
    root.push_attribute(("TYPE", "FOLDER"));
    root.push_attribute(("NAME", "$ROOT"));
    put(w, Event::Start(root))?;
    emit_subnodes(w, &snap.playlists, &mut Vec::new(), keys, smart)?;
    put(w, Event::End(BytesEnd::new("NODE")))?;
    put(w, Event::End(BytesEnd::new("PLAYLISTS")))
}

// ---------------------------------------------------------------------------------------------
// Write: planning and the two modes
// ---------------------------------------------------------------------------------------------

struct Plan<'a> {
    /// Original location key -> the new key of an entry whose file moved (SAFE-12).
    moved: HashMap<String, String>,
    by_key: HashMap<String, &'a SnapTrack>,
    order: Vec<(String, &'a SnapTrack)>,
    ext_to_key: HashMap<&'a str, String>,
}

fn nfc(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    s.nfc().collect()
}

fn plan<'a>(snap: &'a Snapshot, orig_keys: &HashSet<String>) -> Plan<'a> {
    let mut p = Plan {
        moved: HashMap::new(),
        by_key: HashMap::new(),
        order: Vec::new(),
        ext_to_key: HashMap::new(),
    };
    let mut taken: HashSet<String> = HashSet::new();
    // macOS file names reach Traktor as NFD while our library stores NFC: the same file, so keys
    // compare normalized and an existing entry keeps Traktor's own spelling.
    let orig_by_nfc: HashMap<String, &String> = orig_keys.iter().map(|k| (nfc(k), k)).collect();
    for t in &snap.tracks {
        // `key` finds the original entry; `list_key` is what playlists reference.
        let mut list_key = None;
        let key = if orig_keys.contains(&t.external_id) {
            // A relocated track keeps the target's entry but points at its new file.
            let moved = t
                .path
                .as_deref()
                .map(|path| {
                    let (v, d, f) = location_from_path(path);
                    location_key(&v, &d, &f)
                })
                .filter(|nk| {
                    let n = nfc(nk);
                    n != nfc(&t.external_id) && !orig_by_nfc.contains_key(&n)
                });
            if let Some(nk) = moved
                && taken.insert(nk.clone())
            {
                p.moved.insert(t.external_id.clone(), nk.clone());
                list_key = Some(nk);
            }
            t.external_id.clone()
        } else if let Some(path) = t.path.as_deref() {
            let (v, d, f) = location_from_path(path);
            let key = location_key(&v, &d, &f);
            orig_by_nfc
                .get(&nfc(&key))
                .map_or(key, |orig| (*orig).clone())
        } else {
            continue;
        };
        p.ext_to_key
            .entry(t.external_id.as_str())
            .or_insert_with(|| list_key.unwrap_or_else(|| key.clone()));
        if let std::collections::hash_map::Entry::Vacant(v) = p.by_key.entry(key.clone()) {
            v.insert(t);
            p.order.push((key, t));
        }
    }
    p
}

/// New entries (not in the original), once each, as `(track, path)`.
fn new_entries<'a>(plan: &Plan<'a>, orig_keys: &HashSet<String>) -> Vec<&'a SnapTrack> {
    plan.order
        .iter()
        .filter(|(k, t)| !orig_keys.contains(k) && t.path.is_some())
        .map(|(_, t)| *t)
        .collect()
}

fn collection_start(count: usize, orig: Option<&BytesStart<'_>>) -> Result<BytesStart<'static>> {
    patched("COLLECTION", orig, &vec![("ENTRIES", count.to_string())])
}

fn write_collection<W: Write>(
    w: &mut Writer<W>,
    tracks: &[&SnapTrack],
    count: usize,
) -> Result<()> {
    put(w, Event::Start(collection_start(count, None)?))?;
    for t in tracks {
        if let Some(p) = t.path.as_deref() {
            write_new_entry(w, t, p)?;
        }
    }
    put(w, Event::End(BytesEnd::new("COLLECTION")))
}

fn key_map<'a>(plan: &Plan<'a>) -> HashMap<&'a str, String> {
    plan.ext_to_key.clone()
}

fn write_fresh<W: Write>(snap: &Snapshot, w: &mut Writer<W>) -> Result<()> {
    let empty = HashSet::new();
    let plan = plan(snap, &empty);
    let tracks = new_entries(&plan, &empty);
    put(
        w,
        Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), Some("no"))),
    )?;
    let mut nml = BytesStart::new("NML");
    nml.push_attribute(("VERSION", "19"));
    put(w, Event::Start(nml))?;
    let mut head = BytesStart::new("HEAD");
    head.push_attribute(("COMPANY", "www.native-instruments.com"));
    head.push_attribute(("PROGRAM", "Traktor"));
    put(w, Event::Empty(head))?;
    write_collection(w, &tracks, tracks.len())?;
    emit_playlists(w, snap, &key_map(&plan), &[])?;
    put(w, Event::Empty(BytesStart::new("INDEXING")))?;
    put(w, Event::End(BytesEnd::new("NML")))
}

struct Scan {
    keys: Vec<String>,
    smart: Vec<Smart>,
}

/// Records the location key when `e` is a `LOCATION` directly inside a collection `ENTRY`.
fn record_key(path: &[String], e: &BytesStart<'_>, keys: &mut Vec<String>) -> Result<()> {
    let depth = path.len();
    if depth >= 2
        && elem_name(e) == "LOCATION"
        && path.last().map(String::as_str) == Some("ENTRY")
        && path.get(depth - 2).map(String::as_str) == Some("COLLECTION")
    {
        if keys.len() >= MAX_TRACKS {
            return Err(FormatError::TooMany);
        }
        let (vol, dir, file) = loc_attrs(&attrs(e)?);
        keys.push(location_key(&vol, &dir, &file));
    }
    Ok(())
}

/// First pass over the original: entry keys and smartlist subtrees (with their folder path).
fn scan_original(original: &[u8]) -> Result<Scan> {
    let mut src = Source::new(original);
    let mut scan = Scan {
        keys: Vec::new(),
        smart: Vec::new(),
    };
    let mut path: Vec<String> = Vec::new();
    let mut folders: Vec<Option<String>> = Vec::new();
    let mut total_events = 0usize;
    loop {
        let ev = src.next()?;
        match ev {
            Event::Eof => break,
            Event::Empty(e) => record_key(&path, &e, &mut scan.keys)?,
            Event::Start(e) => {
                let n = elem_name(&e);
                record_key(&path, &e, &mut scan.keys)?;
                if n == "NODE" {
                    let a = attrs(&e)?;
                    let name = get(&a, "NAME").unwrap_or("").to_owned();
                    if get(&a, "TYPE") == Some("SMARTLIST") {
                        let mut events = vec![Event::Start(e)];
                        collect_subtree(&mut src, &mut events, MAX_SMART_EVENTS)?;
                        total_events += events.len();
                        if total_events > MAX_SMART_EVENTS {
                            return Err(FormatError::TooMany);
                        }
                        scan.smart.push(Smart {
                            path: folders.iter().flatten().cloned().collect(),
                            events,
                            emitted: Cell::new(false),
                        });
                        continue;
                    }
                    let is_root = name == "$ROOT" && folders.is_empty();
                    folders.push(if is_root { None } else { Some(name) });
                }
                path.push(n);
            }
            Event::End(e) => {
                path.pop();
                if end_name(&e) == "NODE" {
                    folders.pop();
                }
            }
            _ => {}
        }
    }
    Ok(scan)
}

#[allow(clippy::too_many_lines)] // one linear pass over the original; splitting hides the state
fn write_merged<W: Write>(
    snap: &Snapshot,
    original: &[u8],
    drop_missing: bool,
    w: &mut Writer<W>,
) -> Result<()> {
    let scan = scan_original(original)?;
    let orig_keys: HashSet<String> = scan.keys.iter().cloned().collect();
    let plan = plan(snap, &orig_keys);
    let fresh = new_entries(&plan, &orig_keys);
    let kept = scan
        .keys
        .iter()
        .filter(|k| !drop_missing || plan.by_key.contains_key(*k))
        .count();
    let count = kept + fresh.len();
    let keys = key_map(&plan);

    // Smartlists whose folder no longer exists move to the root.
    let mut known = HashSet::new();
    known.insert(Vec::new());
    folder_paths(&snap.playlists, &mut Vec::new(), &mut known);
    let mut smart = scan.smart;
    for s in &mut smart {
        if !known.contains(&s.path) {
            s.path.clear();
        }
    }

    let mut src = Source::new(original);
    let mut path: Vec<String> = Vec::new();
    let mut collection_done = false;
    let mut playlists_done = false;
    let emit_new = |w: &mut Writer<W>| -> Result<()> {
        for t in &fresh {
            if let Some(p) = t.path.as_deref() {
                write_new_entry(w, t, p)?;
            }
        }
        Ok(())
    };
    loop {
        match src.next()? {
            Event::Eof => break,
            Event::Start(e) => {
                let n = elem_name(&e);
                let parent = path.last().map(String::as_str);
                if path.is_empty() && n != "NML" {
                    return Err(invalid());
                }
                if parent == Some("COLLECTION") && n == "ENTRY" {
                    let mut events = vec![Event::Start(e)];
                    collect_subtree(&mut src, &mut events, MAX_ENTRY_EVENTS)?;
                    emit_entry(w, events, &plan, drop_missing)?;
                    continue;
                }
                if parent == Some("NML") && n == "PLAYLISTS" {
                    skip_subtree(&mut src)?;
                    if !collection_done {
                        write_collection(w, &fresh, count)?;
                        collection_done = true;
                    }
                    emit_playlists(w, snap, &keys, &smart)?;
                    playlists_done = true;
                    continue;
                }
                if parent == Some("NML") && n == "COLLECTION" {
                    put(w, Event::Start(collection_start(count, Some(&e))?))?;
                    collection_done = true;
                } else {
                    put(w, Event::Start(e))?;
                }
                path.push(n);
            }
            Event::Empty(e) => {
                let n = elem_name(&e);
                let parent = path.last().map(String::as_str);
                if path.is_empty() && n != "NML" {
                    return Err(invalid());
                }
                if parent == Some("NML") && n == "PLAYLISTS" {
                    if !collection_done {
                        write_collection(w, &fresh, count)?;
                        collection_done = true;
                    }
                    emit_playlists(w, snap, &keys, &smart)?;
                    playlists_done = true;
                } else if parent == Some("NML") && n == "COLLECTION" {
                    put(w, Event::Start(collection_start(count, Some(&e))?))?;
                    emit_new(w)?;
                    put(w, Event::End(BytesEnd::new("COLLECTION")))?;
                    collection_done = true;
                } else {
                    put(w, Event::Empty(e))?;
                }
            }
            Event::End(e) => {
                let n = end_name(&e);
                path.pop();
                let parent = path.last().map(String::as_str);
                if n == "COLLECTION" && parent == Some("NML") {
                    emit_new(w)?;
                }
                if n == "NML" {
                    if !collection_done {
                        write_collection(w, &fresh, count)?;
                    }
                    if !playlists_done {
                        emit_playlists(w, snap, &keys, &smart)?;
                    }
                }
                put(w, Event::End(e))?;
            }
            other => put(w, other)?,
        }
    }
    Ok(())
}

fn emit_entry<W: Write>(
    w: &mut Writer<W>,
    events: Vec<Event<'static>>,
    plan: &Plan<'_>,
    drop_missing: bool,
) -> Result<()> {
    let mut key = None;
    for ev in &events {
        if let Event::Start(e) | Event::Empty(e) = ev
            && elem_name(e) == "LOCATION"
        {
            let (vol, dir, file) = loc_attrs(&attrs(e)?);
            key = Some(location_key(&vol, &dir, &file));
            break;
        }
    }
    match key {
        Some(k) => match plan.by_key.get(&k) {
            Some(t) => {
                let reloc = plan
                    .moved
                    .contains_key(&k)
                    .then(|| t.path.as_deref().map(location_from_path))
                    .flatten();
                write_patched_entry(w, events, t, reloc.as_ref())
            }
            None if drop_missing => Ok(()),
            None => events.into_iter().try_for_each(|ev| put(w, ev)),
        },
        None => events.into_iter().try_for_each(|ev| put(w, ev)),
    }
}

/// Writes `snap` as a `collection.nml`. With `original` (the file we read before), every element
/// and attribute we do not model is kept verbatim (round trip via quick-xml events, not serde);
/// entries are matched by location key; entries not in `snap` are kept unless `drop_missing`
/// (Mirror mode). The playlist tree is rewritten from `snap.playlists`; smartlists are kept.
/// Only `Some` snapshot fields are written: a `None` leaves the original attribute alone.
pub fn write(
    snap: &Snapshot,
    original: Option<&[u8]>,
    drop_missing: bool,
    w: impl Write,
) -> Result<()> {
    let mut w = Writer::new(w);
    match original {
        None => write_fresh(snap, &mut w)?,
        Some(o) => write_merged(snap, o, drop_missing, &mut w)?,
    }
    w.into_inner().flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // tests may unwrap (QUALITY.md)

    use super::*;

    const FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no" ?>
<NML VERSION="19"><HEAD COMPANY="www.native-instruments.com" PROGRAM="Traktor"></HEAD>
<COLLECTION ENTRIES="2">
<ENTRY MODIFIED_DATE="2026/1/2" TITLE="Song &amp; Dance" ARTIST="Ann">
<LOCATION DIR="/:Users/:me/:Music/:" FILE="a.mp3" VOLUME="C:" VOLUMEID="C:"></LOCATION>
<ALBUM TRACK="3" TITLE="Alb"></ALBUM>
<INFO BITRATE="320000" GENRE="House" LABEL="L" COMMENT="c" KEY="4m" PLAYTIME="200" PLAYTIME_FLOAT="200.500000" RANKING="102" IMPORT_DATE="2026/1/2" COLOR="3" PLAYCOUNT="7"></INFO>
<TEMPO BPM="128.000000" BPM_QUALITY="100.000000"></TEMPO>
<LOUDNESS PEAK_DB="-1.0"></LOUDNESS>
<MUSICAL_KEY VALUE="21"></MUSICAL_KEY>
<CUE_V2 NAME="AutoGrid" DISPL_ORDER="0" TYPE="4" START="100.000000" LEN="0.000000" REPEATS="-1" HOTCUE="0"></CUE_V2>
<CUE_V2 NAME="Drop" DISPL_ORDER="0" TYPE="0" START="5000.000000" LEN="0.000000" REPEATS="-1" HOTCUE="2"></CUE_V2>
<CUE_V2 NAME="n.a." DISPL_ORDER="0" TYPE="0" START="7000.000000" LEN="0.000000" REPEATS="-1" HOTCUE="-1"></CUE_V2>
<CUE_V2 NAME="Loop" DISPL_ORDER="0" TYPE="5" START="9000.000000" LEN="2000.000000" REPEATS="-1" HOTCUE="-1"></CUE_V2>
</ENTRY>
<ENTRY TITLE="Other"><LOCATION DIR="/:Music/:" FILE="b.flac" VOLUME="Samsung"></LOCATION></ENTRY>
</COLLECTION>
<PLAYLISTS><NODE TYPE="FOLDER" NAME="$ROOT"><SUBNODES COUNT="3">
<NODE TYPE="FOLDER" NAME="F"><SUBNODES COUNT="2">
<NODE TYPE="PLAYLIST" NAME="P"><PLAYLIST ENTRIES="2" TYPE="LIST" UUID="x"><ENTRY><PRIMARYKEY TYPE="TRACK" KEY="C:/:Users/:me/:Music/:a.mp3"></PRIMARYKEY></ENTRY><ENTRY><PRIMARYKEY TYPE="TRACK" KEY="Samsung/:Music/:b.flac"></PRIMARYKEY></ENTRY></PLAYLIST></NODE>
<NODE TYPE="SMARTLIST" NAME="S"><SMARTLIST UUID="u"><SEARCH_EXPRESSION>x</SEARCH_EXPRESSION></SMARTLIST></NODE>
</SUBNODES></NODE>
</SUBNODES></NODE></PLAYLISTS>
<SOMETHING_NEW KEEP="me"></SOMETHING_NEW>
</NML>"#;

    fn read_str(s: &str) -> Result<Snapshot> {
        read(s.as_bytes())
    }

    #[test]
    fn reads_fixture() {
        let s = read_str(FIXTURE).unwrap();
        assert_eq!(s.app, Some(DjApp::Traktor));
        assert_eq!(s.version.as_deref(), Some("19"));
        assert_eq!(s.tracks.len(), 2);
        let t = &s.tracks[0];
        assert_eq!(t.title.as_deref(), Some("Song & Dance"));
        assert_eq!(t.path.as_deref(), Some("C:/Users/me/Music/a.mp3"));
        assert_eq!(t.external_id, "C:/:Users/:me/:Music/:a.mp3");
        assert_eq!(t.bitrate, Some(320));
        assert_eq!(t.rating, Some(2));
        assert_eq!(t.duration_ms, Some(200_500.0));
        assert_eq!(t.key.as_deref(), Some("Am"));
        assert_eq!(t.color, Some(COLORS[2]));
        assert_eq!(t.date_added_ms, Some(1_767_312_000_000));
        assert_eq!(t.grid.len(), 1);
        assert_eq!(t.cues.len(), 3);
        assert_eq!(t.cues[0].slot, Some(2));
        assert_eq!(t.cues[1].kind, CueKind::Memory);
        assert_eq!(t.cues[2].end_ms, Some(11_000.0));
        assert_eq!(
            s.tracks[1].path.as_deref(),
            Some("/Volumes/Samsung/Music/b.flac")
        );
        // smartlist skipped, folder + playlist kept
        assert_eq!(s.playlists.len(), 1);
    }

    #[test]
    fn fresh_round_trip() {
        let a = read_str(FIXTURE).unwrap();
        let mut out = Vec::new();
        write(&a, None, false, &mut out).unwrap();
        let b = read(out.as_slice()).unwrap();
        assert_eq!(a.tracks, b.tracks);
        assert_eq!(a.playlists, b.playlists);
    }

    #[test]
    fn merged_keeps_unknown() {
        let mut a = read_str(FIXTURE).unwrap();
        a.tracks[0].title = Some("New <T>".to_owned());
        let mut out = Vec::new();
        write(&a, Some(FIXTURE.as_bytes()), false, &mut out).unwrap();
        let text = String::from_utf8(out.clone()).unwrap();
        assert!(text.contains("<LOUDNESS PEAK_DB=\"-1.0\">"));
        assert!(text.contains("MODIFIED_DATE=\"2026/1/2\""));
        assert!(text.contains("<SOMETHING_NEW KEEP=\"me\">"));
        assert!(text.contains("SMARTLIST"));
        let b = read(out.as_slice()).unwrap();
        assert_eq!(b.tracks[0].title.as_deref(), Some("New <T>"));
        assert_eq!(a.tracks[0].cues, b.tracks[0].cues);
        assert_eq!(b.tracks.len(), 2);
        // Mirror mode drops an entry the snapshot no longer has.
        a.tracks.truncate(1);
        let mut out = Vec::new();
        write(&a, Some(FIXTURE.as_bytes()), true, &mut out).unwrap();
        assert_eq!(read(out.as_slice()).unwrap().tracks.len(), 1);
    }

    #[test]
    fn relocated_track_moves_entry_and_playlist_key() {
        let mut a = read_str(FIXTURE).unwrap();
        a.tracks[0].path = Some("C:/New/a.mp3".to_owned());
        let mut out = Vec::new();
        write(&a, Some(FIXTURE.as_bytes()), false, &mut out).unwrap();
        let b = read(out.as_slice()).unwrap();
        assert_eq!(b.tracks.len(), 2);
        assert_eq!(b.tracks[0].path.as_deref(), Some("C:/New/a.mp3"));
        let text = String::from_utf8(out).unwrap();
        assert!(!text.contains("Users/:me"));
        assert!(text.contains("KEY=\"C:/:New/:a.mp3\""));
        assert!(text.contains("VOLUMEID=\"C:\""));
        assert!(!text.contains("KEY=\"C:/:Users"));
    }

    /// macOS file names reach Traktor as NFD; our library stores paths NFC. The same file is not
    /// a relocation (entry and playlist key stay Traktor's), and an unlinked track is no new entry.
    #[test]
    fn nfd_location_is_not_a_move() {
        let nfd = FIXTURE
            .replace("FILE=\"a.mp3\"", "FILE=\"Arrependidac\u{327}o.mp3\"")
            .replace("Music/:a.mp3\"", "Music/:Arrependidac\u{327}o.mp3\"");
        let nfc_path = "C:/Users/me/Music/Arrependida\u{e7}o.mp3";
        // Linked track (external id = Traktor's key), path as our library stores it.
        let mut a = read_str(&nfd).unwrap();
        a.tracks[0].path = Some(nfc_path.to_owned());
        let mut out = Vec::new();
        write(&a, Some(nfd.as_bytes()), false, &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(read(text.as_bytes()).unwrap().tracks.len(), 2);
        assert!(
            text.contains("Arrependidac\u{327}o.mp3"),
            "Traktor's spelling kept"
        );
        assert!(!text.contains("Arrependida\u{e7}o.mp3"), "no NFC copy");
        // Unlinked track (e.g. from a folder scan): matches the NFD entry, no duplicate.
        a.tracks[0].external_id = "ours-1".into();
        let mut out = Vec::new();
        write(&a, Some(nfd.as_bytes()), false, &mut out).unwrap();
        assert_eq!(read(out.as_slice()).unwrap().tracks.len(), 2);
    }

    #[test]
    fn rejects_hostile() {
        let doc = "<!DOCTYPE x [<!ENTITY a 'b'>]><NML></NML>";
        assert!(matches!(read_str(doc), Err(FormatError::Doctype)));
        let deep = format!("<NML>{}{}</NML>", "<A>".repeat(70), "</A>".repeat(70));
        assert!(matches!(read_str(&deep), Err(FormatError::TooDeep)));
        assert!(read_str("<other/>").is_err());
        assert!(read_str("").is_err());
        assert!(matches!(
            write(
                &Snapshot::default(),
                Some(doc.as_bytes()),
                false,
                Vec::new()
            ),
            Err(FormatError::Doctype)
        ));
    }

    #[test]
    fn locations() {
        assert_eq!(
            path_from_location("C:", "/:Users/:me/:", "a.mp3").as_deref(),
            Some("C:/Users/me/a.mp3")
        );
        assert_eq!(
            path_from_location("Macintosh HD", "/:Users/:me/:", "a.mp3").as_deref(),
            Some("/Users/me/a.mp3")
        );
        assert_eq!(
            path_from_location("Disk", "/:Music/:", "a.mp3").as_deref(),
            Some("/Volumes/Disk/Music/a.mp3")
        );
        assert_eq!(path_from_location("C:", "/:..", "a.mp3"), None);
        assert_eq!(path_from_location("C:", "/:a/:", "../a.mp3"), None);
        assert_eq!(path_from_location("C:", "/:a/b/:", "x"), None);
        assert_eq!(
            location_from_path("C:/Users/me/a.mp3"),
            ("C:".into(), "/:Users/:me/:".into(), "a.mp3".into())
        );
        assert_eq!(
            location_from_path("/Volumes/Disk/Music/a.mp3"),
            ("Disk".into(), "/:Music/:".into(), "a.mp3".into())
        );
        assert_eq!(location_key("C:", "/:a/:", "f"), "C:/:a/:f");
    }

    #[test]
    fn key_names_parse() {
        for n in KEY_NAMES {
            assert!(parse_key(n).is_some(), "{n}");
            assert!(key_index(n).is_some(), "{n}");
        }
    }
}

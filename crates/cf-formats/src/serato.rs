//! Serato DJ legacy library: `database V2`, `Subcrates/*.crate`, `SmartCrates/*.scrate` and
//! `neworder.pref` inside a `_Serato_` folder (docs/formats/serato.md §2–4, §10.8–10.9).
//!
//! Serato 4/5 keep their working library in SQLite but export these files and import them back
//! when they change (§10.3), so reading and writing them is the B1 sync path (§10.6). Every file
//! is hostile input: records are length-checked, counts capped, nothing panics. Writers keep every
//! record they don't understand byte for byte.

use std::collections::{HashMap, HashSet};
use std::io::Read as _;
use std::path::Path;

use cf_core::snapshot::{DjApp, SnapNode, SnapTrack, Snapshot, limits};

use crate::FormatError;
use crate::error::Result;

const FMT: &str = "Serato";
pub const DB_FILE: &str = "database V2";
pub const ORDER_FILE: &str = "neworder.pref";
pub const CRATES_DIR: &str = "Subcrates";
pub const SMART_DIR: &str = "SmartCrates";
pub const DB_VERSION: &str = "2.0/Serato Scratch LIVE Database";
pub const CRATE_VERSION: &str = "1.0/Serato ScratchLive Crate";
pub const SMART_VERSION: &str = "1.0/Serato ScratchLive Smart Crate";
/// Between ancestor names in a crate file name (`House%%Deep.crate`).
pub const CRATE_SEP: &str = "%%";
/// Between ancestor names in a smart crate file name (U+226B twice).
pub const SMART_SEP: &str = "\u{226B}\u{226B}";
/// Fields inside one track/crate container (Serato writes ~33).
const MAX_FIELDS: usize = 1024;
/// One crate or smart crate file.
const MAX_CRATE_BYTES: u64 = 64 * 1024 * 1024;

// ---------------------------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------------------------

/// One record: 4-byte ASCII tag + payload (the 4-byte big-endian length is implied).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rec {
    pub tag: [u8; 4],
    pub data: Vec<u8>,
}

impl Rec {
    pub fn new(tag: &[u8; 4], data: Vec<u8>) -> Self {
        Self { tag: *tag, data }
    }

    /// Text record (`t…`/`p…`/`vrsn`): UTF-16BE, no BOM, no terminator.
    pub fn text(tag: &[u8; 4], s: &str) -> Self {
        Self::new(tag, utf16(s))
    }

    pub fn u32(tag: &[u8; 4], v: u32) -> Self {
        Self::new(tag, v.to_be_bytes().to_vec())
    }

    pub fn bool(tag: &[u8; 4], v: bool) -> Self {
        Self::new(tag, vec![u8::from(v)])
    }

    pub fn is(&self, tag: &[u8; 4]) -> bool {
        &self.tag == tag
    }

    pub fn as_text(&self) -> String {
        from_utf16(&self.data)
    }

    pub fn as_u32(&self) -> Option<u32> {
        <[u8; 4]>::try_from(self.data.as_slice())
            .ok()
            .map(u32::from_be_bytes)
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.data.as_slice() {
            [b] => Some(*b != 0),
            _ => None,
        }
    }
}

pub fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

pub fn from_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

/// One level of records. A truncated record or more than `max` records is an error.
pub fn parse(bytes: &[u8], max: usize) -> Result<Vec<Rec>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let head = bytes
            .get(i..i.saturating_add(8))
            .ok_or(FormatError::Invalid(FMT))?;
        let tag = <[u8; 4]>::try_from(&head[..4]).map_err(|_| FormatError::Invalid(FMT))?;
        let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
        let start = i + 8;
        let end = usize::try_from(len)
            .ok()
            .and_then(|n| start.checked_add(n))
            .ok_or(FormatError::Invalid(FMT))?;
        let data = bytes.get(start..end).ok_or(FormatError::Invalid(FMT))?;
        if out.len() >= max {
            return Err(FormatError::TooMany);
        }
        out.push(Rec {
            tag,
            data: data.to_vec(),
        });
        i = end;
    }
    Ok(out)
}

/// The inverse of [`parse`].
pub fn encode(recs: &[Rec]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(recs.iter().map(|r| r.data.len() + 8).sum());
    for r in recs {
        let len = u32::try_from(r.data.len()).map_err(|_| FormatError::TooLarge)?;
        out.extend_from_slice(&r.tag);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&r.data);
    }
    Ok(out)
}

fn first_text(recs: &[Rec], tag: [u8; 4]) -> Option<String> {
    recs.iter().find(|r| r.is(&tag)).map(Rec::as_text)
}

/// The `vrsn` header of a file, if it is the first record.
fn version_of(recs: &[Rec]) -> Option<String> {
    recs.first().filter(|r| r.is(b"vrsn")).map(Rec::as_text)
}

// ---------------------------------------------------------------------------------------------
// Files on disk
// ---------------------------------------------------------------------------------------------

/// The raw files of one `_Serato_` folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Files {
    pub database: Option<Vec<u8>>,
    /// (file stem = full `%%` name, bytes), sorted by name.
    pub crates: Vec<(String, Vec<u8>)>,
    /// (file stem = full `≫≫` name, bytes), sorted by name.
    pub smart: Vec<(String, Vec<u8>)>,
    pub order: Option<Vec<u8>>,
}

/// Reads a regular file (never a symlink, device or FIFO) up to `cap` bytes; `None` if absent.
fn read_file(path: &Path, cap: u64) -> Result<Option<Vec<u8>>> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(None);
    };
    if !meta.file_type().is_file() {
        return Err(FormatError::Invalid(FMT));
    }
    if meta.len() > cap {
        return Err(FormatError::TooLarge);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(cap + 1)
        .read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > cap) {
        return Err(FormatError::TooLarge);
    }
    Ok(Some(bytes))
}

/// Every `*.<ext>` regular file of `dir` (absent dir = none). File names that are not valid
/// Unicode are skipped: Serato itself treats them as changed (§10.3).
fn read_dir_files(dir: &Path, ext: &str, budget: &mut u64) -> Result<Vec<(String, Vec<u8>)>> {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return Ok(Vec::new());
    };
    if !meta.file_type().is_dir() {
        return Err(FormatError::Invalid(FMT));
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if out.len() >= limits::MAX_LISTS {
            return Err(FormatError::TooMany);
        }
        if let Some(bytes) = read_file(&path, MAX_CRATE_BYTES.min(*budget))? {
            *budget = budget.saturating_sub(bytes.len() as u64);
            out.push((stem.to_owned(), bytes));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Loads a `_Serato_` folder. All files together stay under `MAX_FILE_BYTES`.
pub fn load(dir: &Path) -> Result<Files> {
    let meta = std::fs::symlink_metadata(dir).map_err(|_| FormatError::Invalid(FMT))?;
    if !meta.file_type().is_dir() {
        return Err(FormatError::Invalid(FMT));
    }
    let mut budget = limits::MAX_FILE_BYTES;
    let database = read_file(&dir.join(DB_FILE), budget)?;
    budget = budget.saturating_sub(database.as_ref().map_or(0, |d| d.len() as u64));
    let order = read_file(&dir.join(ORDER_FILE), MAX_CRATE_BYTES)?;
    let crates = read_dir_files(&dir.join(CRATES_DIR), "crate", &mut budget)?;
    let smart = read_dir_files(&dir.join(SMART_DIR), "scrate", &mut budget)?;
    Ok(Files {
        database,
        crates,
        smart,
        order,
    })
}

// ---------------------------------------------------------------------------------------------
// Paths
// ---------------------------------------------------------------------------------------------

/// The root that `pfil`/`ptrk` paths are relative to, for a `_Serato_` folder (§1.1), with a
/// trailing `/`. Windows: the drive (`C:/`). Elsewhere: `/` for the boot volume (a folder in a
/// home directory), else the volume that holds `_Serato_` (`/Volumes/USB/`).
pub fn drive_root(serato_dir: &str) -> String {
    let p = serato_dir.replace('\\', "/");
    let b = p.as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return format!("{}/", p[..2].to_ascii_uppercase());
    }
    if p.starts_with("/Users/") || p.starts_with("/home/") || p.starts_with("/root/") {
        return "/".into();
    }
    let trimmed = p.trim_end_matches('/');
    match trimmed.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => format!("{parent}/"),
        _ => "/".into(),
    }
}

/// `root` + a drive-relative Serato path.
pub fn absolute(root: &str, rel: &str) -> String {
    format!("{root}{}", rel.trim_start_matches('/'))
}

/// A path on `root`'s drive as Serato stores it (no root, `/` separators); `None` for a path on
/// another drive (a drive's `_Serato_` can only list its own files, §1.1).
pub fn relative(root: &str, path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    let windows = root.len() == 3 && root.as_bytes()[1] == b':';
    let head = p.get(..root.len())?;
    let same = if windows {
        head.eq_ignore_ascii_case(root)
    } else {
        head == root
    };
    let rest = p.get(root.len()..)?;
    (same && !rest.is_empty()).then(|| rest.to_owned())
}

/// Case-insensitive match key for a drive-relative path (Serato matches crate entries by path).
fn path_key(rel: &str) -> String {
    rel.to_lowercase()
}

// ---------------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------------

fn text_field(recs: &[Rec], tag: [u8; 4]) -> Option<String> {
    first_text(recs, tag)
        .map(|s| s.trim().chars().take(limits::MAX_TEXT).collect::<String>())
        .filter(|s| !s.is_empty())
}

fn u32_field(recs: &[Rec], tag: [u8; 4]) -> Option<u32> {
    recs.iter().find(|r| r.is(&tag)).and_then(Rec::as_u32)
}

/// Leading number of a text such as `1376.0kbps` or `44.1k`.
fn leading_number(s: &str) -> Option<f64> {
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(s.len());
    s[..end].parse().ok()
}

/// `tlen`: `MM:SS.cc` (or `H:MM:SS.cc`) to ms.
pub fn parse_length(s: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in s.trim().split(':') {
        let v: f64 = part.parse().ok()?;
        if !v.is_finite() || v < 0.0 {
            return None;
        }
        total = total * 60.0 + v;
    }
    (total > 0.0).then_some(total * 1000.0)
}

/// `tlen` text for a duration in ms (`02:52.71`).
pub fn format_length(ms: f64) -> String {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped, rounded
    let cs = (ms.max(0.0) / 10.0).round() as u64;
    format!("{:02}:{:02}.{:02}", cs / 6000, (cs / 100) % 60, cs % 100)
}

#[allow(clippy::cast_possible_truncation)] // checked ranges
fn track_from(fields: &[Rec], root: &str) -> Option<SnapTrack> {
    let rel = text_field(fields, *b"pfil")?;
    let sample_rate = text_field(fields, *b"tsmp").and_then(|s| {
        let n = leading_number(&s)?;
        let hz = if s.trim_end().ends_with('k') {
            n * 1000.0
        } else {
            n
        };
        (hz > 0.0 && hz < 1e7).then(|| hz.round() as i32)
    });
    let year = text_field(fields, *b"ttyr").and_then(|s| {
        let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
        digits
            .parse::<i32>()
            .ok()
            .filter(|y| (1..10_000).contains(y))
    });
    let date_added_ms = u32_field(fields, *b"uadd")
        .map(i64::from)
        .or_else(|| text_field(fields, *b"tadd").and_then(|s| s.parse().ok()))
        .filter(|s| *s > 0)
        .map(|s| s * 1000);
    Some(SnapTrack {
        path: Some(absolute(root, &rel)),
        external_id: rel,
        title: text_field(fields, *b"tsng"),
        artist: text_field(fields, *b"tart"),
        remixer: text_field(fields, *b"trmx"),
        album: text_field(fields, *b"talb"),
        label: text_field(fields, *b"tlbl"),
        genre: text_field(fields, *b"tgen"),
        composer: text_field(fields, *b"tcmp"),
        grouping: text_field(fields, *b"tgrp"),
        comment: text_field(fields, *b"tcom"),
        year,
        track_no: u32_field(fields, *b"utkn").and_then(|n| i32::try_from(n).ok()),
        disc_no: u32_field(fields, *b"udsc").and_then(|n| i32::try_from(n).ok()),
        bpm: text_field(fields, *b"tbpm")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|b| b.is_finite() && *b > 0.0),
        key: text_field(fields, *b"tkey"),
        color: u32_field(fields, *b"ulbl").map(|c| c & 0x00FF_FFFF),
        play_count: u32_field(fields, *b"utpc").map(i64::from),
        date_added_ms,
        duration_ms: text_field(fields, *b"tlen").and_then(|s| parse_length(&s)),
        bitrate: text_field(fields, *b"tbit")
            .and_then(|s| leading_number(&s))
            .filter(|n| *n > 0.0 && *n < 1e6)
            .map(|n| n.round() as i32),
        sample_rate,
        file_size: u32_field(fields, *b"ufsb").map(i64::from),
        kind: text_field(fields, *b"ttyp"),
        ..SnapTrack::default()
    })
}

/// Crate names from `neworder.pref` (UTF-16BE `[crate]<name>` lines, §10.8), in display order.
pub fn parse_order(bytes: &[u8]) -> Vec<String> {
    from_utf16(bytes)
        .lines()
        .filter_map(|l| l.strip_prefix("[crate]"))
        .map(|n| n.trim_end_matches('\r').to_owned())
        .filter(|n| !n.is_empty())
        .take(limits::MAX_LISTS)
        .collect()
}

/// `ptrk` entries of a crate or smart crate.
fn crate_entries(recs: &[Rec]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for r in recs.iter().filter(|r| r.is(b"otrk")) {
        let inner = parse(&r.data, MAX_FIELDS)?;
        if let Some(p) = text_field(&inner, *b"ptrk") {
            if out.len() >= limits::MAX_PLAYLIST_ENTRIES {
                return Err(FormatError::TooMany);
            }
            out.push(p);
        }
    }
    Ok(out)
}

/// A crate tree node while reading: `own` = the crate's own tracks when its file exists.
#[derive(Default)]
struct Node {
    name: String,
    own: Option<Vec<String>>,
    children: Vec<Node>,
}

impl Node {
    fn insert(&mut self, parts: &[&str], entries: Vec<String>) {
        let Some((first, rest)) = parts.split_first() else {
            self.own = Some(entries);
            return;
        };
        let idx = if let Some(i) = self.children.iter().position(|c| c.name == *first) {
            i
        } else {
            self.children.push(Node {
                name: (*first).to_owned(),
                ..Node::default()
            });
            self.children.len() - 1
        };
        self.children[idx].insert(rest, entries);
    }

    /// A crate with children becomes a folder whose first child is a playlist with the same
    /// name holding the crate's own tracks (SYNC-15 "parent-crate tracks as a list").
    fn into_snap(self) -> SnapNode {
        if self.children.is_empty() {
            return SnapNode::Playlist {
                name: self.name,
                entries: self.own.unwrap_or_default(),
            };
        }
        let mut children = Vec::with_capacity(self.children.len() + 1);
        if let Some(entries) = self.own.filter(|e| !e.is_empty()) {
            children.push(SnapNode::Playlist {
                name: self.name.clone(),
                entries,
            });
        }
        children.extend(self.children.into_iter().map(Node::into_snap));
        SnapNode::Folder {
            name: self.name,
            children,
        }
    }
}

/// Reads a loaded `_Serato_` folder. `root` = [`drive_root`] of the folder.
/// `Snapshot::version` is left for the caller (it comes from the SQLite library, SAFE-06).
pub fn read(files: &Files, root: &str) -> Result<Snapshot> {
    let mut tracks: Vec<SnapTrack> = Vec::new();
    // Path key → external_id (the exact `pfil`).
    let mut by_key: HashMap<String, String> = HashMap::new();
    if let Some(db) = &files.database {
        let top = parse(db, limits::MAX_TRACKS + 64)?;
        if !version_of(&top).is_some_and(|v| v.starts_with("2.0/")) {
            return Err(FormatError::Invalid(FMT));
        }
        for r in top.iter().filter(|r| r.is(b"otrk")) {
            let fields = parse(&r.data, MAX_FIELDS)?;
            let Some(t) = track_from(&fields, root) else {
                continue;
            };
            let key = path_key(&t.external_id);
            if by_key.contains_key(&key) {
                continue;
            }
            by_key.insert(key, t.external_id.clone());
            tracks.push(t);
        }
    }
    // Crate entries resolve to a database track by path; a path the database lacks becomes a
    // minimal track (Serato adds such files on import too, §10.3).
    let mut resolve = |rel: String, tracks: &mut Vec<SnapTrack>| -> Result<String> {
        let key = path_key(&rel);
        if let Some(id) = by_key.get(&key) {
            return Ok(id.clone());
        }
        if tracks.len() >= limits::MAX_TRACKS {
            return Err(FormatError::TooMany);
        }
        by_key.insert(key, rel.clone());
        tracks.push(SnapTrack {
            path: Some(absolute(root, &rel)),
            external_id: rel.clone(),
            ..SnapTrack::default()
        });
        Ok(rel)
    };

    let order = files.order.as_deref().map(parse_order).unwrap_or_default();
    let rank: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    let mut lists: Vec<(&str, &str, &Vec<u8>, bool)> = files
        .crates
        .iter()
        .map(|(n, b)| (n.as_str(), CRATE_SEP, b, false))
        .chain(
            files
                .smart
                .iter()
                .map(|(n, b)| (n.as_str(), SMART_SEP, b, true)),
        )
        .collect();
    // neworder.pref first, the rest by name (stable: files are sorted already).
    lists.sort_by_key(|(n, _, _, smart)| (*smart, rank.get(n).copied().unwrap_or(usize::MAX)));

    let mut tree = Node::default();
    for (name, sep, bytes, smart) in lists {
        let parts: Vec<&str> = name.split(sep).filter(|p| !p.is_empty()).collect();
        if parts.is_empty() || parts.len() > limits::MAX_DEPTH {
            continue;
        }
        let recs = parse(bytes, limits::MAX_PLAYLIST_ENTRIES + 1024)?;
        let expected = if smart { SMART_VERSION } else { CRATE_VERSION };
        // Serato skips the contents of a crate with another header (§3); so do we.
        if version_of(&recs).as_deref() != Some(expected) {
            continue;
        }
        let mut entries = Vec::new();
        for rel in crate_entries(&recs)? {
            entries.push(resolve(rel, &mut tracks)?);
        }
        tree.insert(&parts, entries);
    }

    Ok(Snapshot {
        app: Some(DjApp::Serato),
        version: None,
        tracks,
        playlists: tree.children.into_iter().map(Node::into_snap).collect(),
    })
}

/// Names of the crate files in `files` whose header Serato would reject (shown as a warning).
pub fn bad_headers(files: &Files) -> Vec<String> {
    let mut out = Vec::new();
    for (list, expected) in [
        (&files.crates, CRATE_VERSION),
        (&files.smart, SMART_VERSION),
    ] {
        for (name, bytes) in list {
            let ok = parse(bytes, limits::MAX_PLAYLIST_ENTRIES + 1024)
                .ok()
                .and_then(|r| version_of(&r))
                .as_deref()
                == Some(expected);
            if !ok {
                out.push(name.clone());
            }
        }
    }
    out
}

/// Every drive-relative path listed in `database V2` (for duplicate checks on write).
pub fn database_paths(files: &Files) -> Result<HashSet<String>> {
    let mut out = HashSet::new();
    if let Some(db) = &files.database {
        let top = parse(db, limits::MAX_TRACKS + 64)?;
        for r in top.iter().filter(|r| r.is(b"otrk")) {
            if let Some(p) = text_field(&parse(&r.data, MAX_FIELDS)?, *b"pfil") {
                out.insert(path_key(&p));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_and_reject_truncation() {
        let recs = vec![
            Rec::text(b"vrsn", CRATE_VERSION),
            Rec::new(
                b"otrk",
                encode(&[Rec::text(b"ptrk", "Music/a.mp3")]).unwrap(),
            ),
        ];
        let bytes = encode(&recs).unwrap();
        assert_eq!(parse(&bytes, 10).unwrap(), recs);
        assert!(parse(&bytes[..bytes.len() - 1], 10).is_err());
        assert!(matches!(parse(&bytes, 1), Err(FormatError::TooMany)));
        // A length pointing past the end.
        assert!(parse(b"otrk\xff\xff\xff\xff", 10).is_err());
    }

    #[test]
    fn roots_and_relative_paths() {
        assert_eq!(drive_root("C:/Users/me/Music/_Serato_"), "C:/");
        assert_eq!(drive_root("d:\\_Serato_"), "D:/");
        assert_eq!(drive_root("/Users/me/Music/_Serato_"), "/");
        assert_eq!(drive_root("/Volumes/USB/_Serato_"), "/Volumes/USB/");
        assert_eq!(
            relative("C:/", "c:/Music/a.mp3").as_deref(),
            Some("Music/a.mp3")
        );
        assert_eq!(relative("C:/", "D:/Music/a.mp3"), None);
        assert_eq!(relative("/Volumes/USB/", "/Users/me/a.mp3"), None);
        assert_eq!(parse_length("02:52.71"), Some(172_710.0));
        assert_eq!(format_length(172_714.0), "02:52.71");
    }

    #[test]
    fn reads_tracks_crates_and_order() {
        let track = encode(&[
            Rec::text(b"ttyp", "flac"),
            Rec::text(b"pfil", "Music/a.flac"),
            Rec::text(b"tsng", "A"),
            Rec::text(b"tbpm", "118.00"),
            Rec::text(b"tsmp", "44.1k"),
            Rec::text(b"tbit", "1376.0kbps"),
            Rec::u32(b"uadd", 10),
            Rec::u32(b"ulbl", 0xFF_9999),
        ])
        .unwrap();
        let db = encode(&[Rec::text(b"vrsn", DB_VERSION), Rec::new(b"otrk", track)]).unwrap();
        let entry = |p: &str| Rec::new(b"otrk", encode(&[Rec::text(b"ptrk", p)]).unwrap());
        let krate = |ps: &[&str]| {
            let mut r = vec![Rec::text(b"vrsn", CRATE_VERSION)];
            r.extend(ps.iter().map(|p| entry(p)));
            encode(&r).unwrap()
        };
        let files = Files {
            database: Some(db),
            crates: vec![
                ("B".into(), krate(&["MUSIC/A.FLAC"])),
                ("Z".into(), krate(&["Music/new.mp3"])),
                ("Z%%Child".into(), krate(&["Music/a.flac"])),
            ],
            smart: vec![],
            order: Some(utf16(
                "[begin record]\n[crate]Z\n[crate]Z%%Child\n[crate]B\n[end record]\n",
            )),
        };
        let snap = read(&files, "C:/").unwrap();
        assert_eq!(snap.tracks.len(), 2);
        let t = &snap.tracks[0];
        assert_eq!(t.path.as_deref(), Some("C:/Music/a.flac"));
        assert_eq!(
            (t.sample_rate, t.bitrate, t.color),
            (Some(44_100), Some(1376), Some(0xFF_9999))
        );
        assert_eq!(t.date_added_ms, Some(10_000));
        let names: Vec<_> = snap
            .playlists
            .iter()
            .map(|n| match n {
                SnapNode::Folder { name, children } => format!("{name}/{}", children.len()),
                SnapNode::Playlist { name, entries } => format!("{name}:{}", entries[0]),
            })
            .collect();
        assert_eq!(names, ["Z/2", "B:Music/a.flac"]);
    }
}

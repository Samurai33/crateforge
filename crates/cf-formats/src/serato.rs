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

use cf_core::snapshot::{DjApp, GridMarker, SnapCue, SnapNode, SnapTrack, Snapshot, limits};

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

/// A drive-relative path from a Serato file is usable: no NUL, no `..` segment (like the other
/// adapters; `fs_guard` still checks every file operation later).
pub fn safe_rel(rel: &str) -> bool {
    !rel.contains('\0') && !rel.replace('\\', "/").split('/').any(|s| s == "..")
}

/// Case-insensitive match key for a drive-relative path (Serato matches crate entries by path).
/// How two paths are compared: case-insensitive (macOS and Windows file systems) and
/// normalization-insensitive. macOS hands Serato NFD names (`Arrependidaço` as `c` + U+0327) while
/// our library stores NFC: 1,691 of 6,928 tracks in a real 4.0.9 library (serato.md §10.13).
fn path_key(rel: &str) -> String {
    use unicode_normalization::UnicodeNormalization as _;
    rel.nfc().collect::<String>().to_lowercase()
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
    let rel = text_field(fields, *b"pfil").filter(|p| safe_rel(p))?;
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
        if let Some(p) = text_field(&inner, *b"ptrk").filter(|p| safe_rel(p)) {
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

// ---------------------------------------------------------------------------------------------
// Writing (docs/formats/serato.md §10.6 step 3, proven by §10.9)
// ---------------------------------------------------------------------------------------------

/// The column set Serato 5.1 gives a crate (§10.8), for crates we create.
const DEFAULT_COLUMNS: [(&str, &str); 7] = [
    ("song", "250"),
    ("artist", "250"),
    ("bpm", "30"),
    ("key", "30"),
    ("album", "250"),
    ("length", "250"),
    ("comment", "250"),
];

/// What an export changes in a `_Serato_` folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WritePlan {
    /// (path relative to `_Serato_`, new bytes) — only files whose bytes change.
    pub files: Vec<(String, Vec<u8>)>,
    /// Our tracks on another drive than this `_Serato_` (Serato can't list them here, §1.1).
    pub other_drive: Vec<String>,
    /// What the files above change, for the preview (exact: counted while writing).
    pub tracks_added: u32,
    pub tracks_updated: u32,
    pub crates_added: u32,
    pub crates_updated: u32,
}

/// Serato's file type for a path: the extension, `wave` for WAV (`wav` makes Serato drop the
/// track, §6), `aiff` for `.aif`.
fn file_type(rel: &str) -> String {
    let ext = rel
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "wav" => "wave".into(),
        "aif" => "aiff".into(),
        _ => ext,
    }
}

/// Sets a text record (replacing the first one with that tag, or inserting it after the last
/// text record). `true` when the bytes changed.
fn set_text(fields: &mut Vec<Rec>, tag: [u8; 4], value: &str) -> bool {
    let data = utf16(value);
    if let Some(r) = fields.iter_mut().find(|r| r.tag == tag) {
        if r.data == data {
            return false;
        }
        r.data = data;
        return true;
    }
    let at = fields
        .iter()
        .rposition(|r| matches!(r.tag[0], b't' | b'p'))
        .map_or(fields.len(), |i| i + 1);
    fields.insert(at, Rec::new(&tag, data));
    true
}

fn set_u32(fields: &mut Vec<Rec>, tag: [u8; 4], value: u32, after: [u8; 4]) -> bool {
    let data = value.to_be_bytes().to_vec();
    if let Some(r) = fields.iter_mut().find(|r| r.tag == tag) {
        if r.data == data {
            return false;
        }
        r.data = data;
        return true;
    }
    let at = fields
        .iter()
        .position(|r| r.tag == after)
        .map_or(fields.len(), |i| i + 1);
    fields.insert(at, Rec::new(&tag, data));
    true
}

/// Writes our values into a track's records. Only fields we hold a value for are touched; every
/// other record (Serato's flags, unknown tags) stays byte for byte (§10.9: the import takes the
/// whole record, so a missing field would erase Serato's value).
fn apply_fields(fields: &mut Vec<Rec>, t: &SnapTrack) -> bool {
    let mut changed = false;
    let texts: [([u8; 4], Option<&String>); 9] = [
        (*b"tsng", t.title.as_ref()),
        (*b"tart", t.artist.as_ref()),
        (*b"talb", t.album.as_ref()),
        (*b"tgen", t.genre.as_ref()),
        (*b"tcom", t.comment.as_ref()),
        (*b"tgrp", t.grouping.as_ref()),
        (*b"tcmp", t.composer.as_ref()),
        (*b"tlbl", t.label.as_ref()),
        (*b"trmx", t.remixer.as_ref()),
    ];
    for (tag, value) in texts {
        if let Some(v) = value.map(|v| v.trim()).filter(|v| !v.is_empty()) {
            // We read text trimmed: Serato's `"Beyoncé "` is our `"Beyoncé"`, not an edit.
            if first_text(fields, tag).is_some_and(|cur| cur.trim() == v) {
                continue;
            }
            changed |= set_text(fields, tag, v);
        }
    }
    // Serato shows keys in musical notation (§2.2). The same key in another spelling (`F#m` vs
    // `Gbm`) is not a change: Serato's text stays.
    if let Some(k) = t.key.as_deref().and_then(cf_core::key::parse_key) {
        let cur = first_text(fields, *b"tkey").and_then(|c| cf_core::key::parse_key(&c));
        if cur != Some(k) {
            changed |= set_text(fields, *b"tkey", k.musical);
        }
    }
    if let Some(bpm) = t.bpm.filter(|b| b.is_finite() && *b > 0.0) {
        let cur = first_text(fields, *b"tbpm").and_then(|c| c.trim().parse::<f64>().ok());
        if cur.is_none_or(|c| (c - bpm).abs() >= 0.005) {
            changed |= set_text(fields, *b"tbpm", &format!("{bpm:.2}"));
        }
    }
    // Serato copies the year tag as text; only replace when the year itself differs.
    if let Some(y) = t.year.filter(|y| *y > 0) {
        let cur = first_text(fields, *b"ttyr").unwrap_or_default();
        if !cur.starts_with(&y.to_string()) {
            changed |= set_text(fields, *b"ttyr", &y.to_string());
        }
    }
    // Our library keeps 8 color labels; Serato a pastel palette. The same label is not a change
    // (Serato's exact shade stays); a different one is written as Serato's nearest shade.
    if let Some(c) = t.color {
        let ours = cf_core::color::TrackColor::nearest(c);
        let theirs = u32_field(fields, *b"ulbl").map(cf_core::color::TrackColor::nearest);
        if theirs != Some(ours) {
            changed |= set_u32(fields, *b"ulbl", serato_shade(ours.rgb()), *b"utpc");
        }
    }
    changed
}

/// Serato's track color palette (docs/formats/serato.md §5.2), without white/grey (no color).
const TRACK_PALETTE: [u32; 18] = [
    0xFF_99FF, 0xFF_99DD, 0xFF_99BB, 0xFF_9999, 0xFF_BB99, 0xFF_DD99, 0xFF_FF99, 0xDD_FF99,
    0xBB_FF99, 0x99_FF99, 0x99_FFBB, 0x99_FFDD, 0x99_FFFF, 0x99_DDFF, 0x99_BBFF, 0x99_99FF,
    0xBB_99FF, 0xDD_99FF,
];

/// The Serato shade closest in hue to `rgb` whose label stays the same in our palette.
fn serato_shade(rgb: u32) -> u32 {
    let label = cf_core::color::TrackColor::nearest(rgb);
    let channels = |v: u32| [(v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF].map(i64::from);
    let dist = |p: u32| {
        channels(p)
            .iter()
            .zip(channels(rgb))
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<i64>()
    };
    TRACK_PALETTE
        .into_iter()
        .filter(|p| cf_core::color::TrackColor::nearest(*p) == label)
        .min_by_key(|p| dist(*p))
        // No shade keeps the label (e.g. a very dark color): keep our exact value.
        .unwrap_or(rgb & 0x00FF_FFFF)
}

/// The records of a new track: type, path and our fields (Serato fills the rest on import).
fn new_track(rel: &str, t: &SnapTrack) -> Vec<Rec> {
    let mut fields = vec![Rec::text(b"ttyp", &file_type(rel)), Rec::text(b"pfil", rel)];
    apply_fields(&mut fields, t);
    if let Some(ms) = t.duration_ms.filter(|d| *d > 0.0) {
        set_text(&mut fields, *b"tlen", &format_length(ms));
    }
    if let Some(added) = t
        .date_added_ms
        .and_then(|ms| u32::try_from(ms / 1000).ok())
        .filter(|s| *s > 0)
    {
        set_u32(&mut fields, *b"uadd", added, *b"tkey");
    }
    fields
}

/// Crates to write: (full `%%` name, drive-relative entries) in tree order, parent first. A
/// folder's first child playlist with the folder's own name is the parent crate's tracks (the
/// inverse of [`read`]); a folder without one becomes an empty parent crate.
fn flatten(
    nodes: &[SnapNode],
    prefix: &str,
    rel_of: &dyn Fn(&str) -> Option<String>,
    out: &mut Vec<(String, Vec<String>)>,
    depth: usize,
) {
    if depth > limits::MAX_DEPTH {
        return;
    }
    for n in nodes {
        match n {
            SnapNode::Playlist { name, entries } => {
                let rels = entries.iter().filter_map(|e| rel_of(e)).collect();
                out.push((format!("{prefix}{}", clean_name(name)), rels));
            }
            SnapNode::Folder { name, children } => {
                let full = format!("{prefix}{}", clean_name(name));
                let (own, rest) = match children.first() {
                    Some(SnapNode::Playlist { name: n, entries }) if n == name => (
                        entries.iter().filter_map(|e| rel_of(e)).collect(),
                        &children[1..],
                    ),
                    _ => (Vec::new(), children.as_slice()),
                };
                out.push((full.clone(), own));
                flatten(rest, &format!("{full}{CRATE_SEP}"), rel_of, out, depth + 1);
            }
        }
    }
}

/// A crate name that is safe as a file name part: no separators, no reserved characters.
fn clean_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .replace(CRATE_SEP, "%");
    // A crate file name holds the whole `%%` path; keep it well under file name limits (255).
    let s: String = s.trim().chars().take(MAX_NAME_CHARS).collect();
    let s = s.trim().trim_end_matches('.').to_owned();
    if s.is_empty() {
        return "-".into();
    }
    // Windows device names (also with an extension, and the superscript-digit forms) can't be
    // file names: `NUL.crate` would not be a file (SECURITY.md §2).
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.chars().count() == 4
        && stem
            .chars()
            .nth(3)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')));
    if reserved { format!("{s}_") } else { s }
}

/// Longest crate name part we write (characters).
const MAX_NAME_CHARS: usize = 120;

fn crate_bytes(header: &[Rec], entries: &[String]) -> Result<Vec<u8>> {
    let mut recs = header.to_vec();
    for e in entries {
        recs.push(Rec::new(b"otrk", encode(&[Rec::text(b"ptrk", e)])?));
    }
    encode(&recs)
}

fn order_bytes(names: &[String]) -> Vec<u8> {
    let mut s = String::from("[begin record]\n");
    for n in names {
        s.push_str("[crate]");
        s.push_str(n);
        s.push('\n');
    }
    s.push_str("[end record]\n");
    utf16(&s)
}

/// The new `database V2`, or `None` when no track changes: existing records updated in place,
/// new tracks appended.
fn write_database(
    snap: &Snapshot,
    original: &Files,
    rel_by_id: &mut HashMap<&str, String>,
    plan: &mut WritePlan,
) -> Result<Option<Vec<u8>>> {
    let mut top = match &original.database {
        Some(db) => parse(db, limits::MAX_TRACKS + 64)?,
        None => vec![Rec::text(b"vrsn", DB_VERSION)],
    };
    // Path key → (record index, Serato's exact `pfil` spelling).
    let mut index: HashMap<String, (usize, String)> = HashMap::new();
    for (i, r) in top.iter().enumerate().filter(|(_, r)| r.is(b"otrk")) {
        if let Some(p) = text_field(&parse(&r.data, MAX_FIELDS)?, *b"pfil") {
            index.entry(path_key(&p)).or_insert((i, p));
        }
    }
    let mut changed = original.database.is_none();
    for t in &snap.tracks {
        let Some(rel) = rel_by_id.get_mut(t.external_id.as_str()) else {
            continue;
        };
        if let Some((i, spelling)) = index.get(&path_key(rel)) {
            let i = *i;
            // Crates must name the track exactly as the database does (NFD on macOS).
            rel.clone_from(spelling);
            let mut fields = parse(&top[i].data, MAX_FIELDS)?;
            if apply_fields(&mut fields, t) {
                top[i].data = encode(&fields)?;
                changed = true;
                plan.tracks_updated += 1;
            }
        } else {
            if top.len() >= limits::MAX_TRACKS {
                return Err(FormatError::TooMany);
            }
            index.insert(path_key(rel), (top.len(), rel.clone()));
            top.push(Rec::new(b"otrk", encode(&new_track(rel, t))?));
            changed = true;
            plan.tracks_added += 1;
        }
    }
    if changed {
        Ok(Some(encode(&top)?))
    } else {
        Ok(None)
    }
}

/// Plans the legacy files for `snap` (our converted snapshot) over `original`. Merge only
/// (SAFE-01): tracks are added or updated, never removed; the crates we export are replaced by
/// our contents; every other crate, smart crate and record is left as it is.
pub fn write(snap: &Snapshot, original: &Files, root: &str) -> Result<WritePlan> {
    let mut plan = WritePlan::default();
    // Our track id → drive-relative path.
    let mut rel_by_id: HashMap<&str, String> = HashMap::new();
    for t in &snap.tracks {
        let Some(path) = t.path.as_deref() else {
            continue; // streaming references: refused (§6)
        };
        match relative(root, path) {
            Some(rel) => {
                rel_by_id.insert(t.external_id.as_str(), rel);
            }
            None => plan.other_drive.push(path.to_owned()),
        }
    }

    if let Some(db) = write_database(snap, original, &mut rel_by_id, &mut plan)? {
        plan.files.push((DB_FILE.into(), db));
    }

    // Crates
    let rel_of = |id: &str| rel_by_id.get(id).cloned();
    let mut lists = Vec::new();
    flatten(&snap.playlists, "", &rel_of, &mut lists, 0);
    // File systems here are case-insensitive (Windows, macOS): "house" is Serato's `House.crate`.
    // Match case-insensitively and keep Serato's exact file name.
    let existing: HashMap<String, (&str, &Vec<u8>)> = original
        .crates
        .iter()
        .map(|(n, b)| (n.to_lowercase(), (n.as_str(), b)))
        .collect();
    let default_header: Vec<Rec> = std::iter::once(Rec::text(b"vrsn", CRATE_VERSION))
        .chain(DEFAULT_COLUMNS.iter().map(|(name, width)| {
            Rec::new(
                b"ovct",
                encode(&[Rec::text(b"tvcn", name), Rec::text(b"tvcw", width)]).unwrap_or_default(),
            )
        }))
        .collect();
    // Serato's smart crates come back from our library as plain lists (we can't hold their rules
    // yet): never write them as crates, Serato keeps the real ones.
    let mut written: HashSet<String> = original
        .smart
        .iter()
        .map(|(n, _)| n.replace(SMART_SEP, CRATE_SEP).to_lowercase())
        .collect();
    lists.retain(|(name, _)| !written.contains(&name.to_lowercase()));
    for (name, entries) in &lists {
        // Two lists with the same path (same names): the first wins, like a file system would.
        if !written.insert(name.to_lowercase()) {
            continue;
        }
        let found = existing.get(&name.to_lowercase()).copied();
        // A parent crate with no tracks of its own lives only in neworder.pref: Serato 4.0.9
        // keeps `Leo%%pop.crate` with no `Leo.crate`. Creating one would be an edit nobody made.
        let child_prefix = format!("{}{CRATE_SEP}", name.to_lowercase());
        if found.is_none()
            && entries.is_empty()
            && lists
                .iter()
                .any(|(n, _)| n.to_lowercase().starts_with(&child_prefix))
        {
            continue;
        }
        let header = match found {
            Some((_, bytes)) => {
                let recs = parse(bytes, limits::MAX_PLAYLIST_ENTRIES + 1024)?;
                if version_of(&recs).as_deref() == Some(CRATE_VERSION) {
                    recs.into_iter().filter(|r| !r.is(b"otrk")).collect()
                } else {
                    default_header.clone()
                }
            }
            None => default_header.clone(),
        };
        let bytes = crate_bytes(&header, entries)?;
        let file = match found {
            None => {
                plan.crates_added += 1;
                name.as_str()
            }
            Some((exact, b)) if *b != bytes => {
                plan.crates_updated += 1;
                exact
            }
            Some(_) => continue,
        };
        plan.files
            .push((format!("{CRATES_DIR}/{file}.crate"), bytes));
    }

    // neworder.pref: keep Serato's order, append our new crates (parent before child).
    let mut order = original
        .order
        .as_deref()
        .map(parse_order)
        .unwrap_or_default();
    let known: HashSet<String> = order.iter().map(|n| n.to_lowercase()).collect();
    let mut added = false;
    for (name, _) in &lists {
        if !known.contains(&name.to_lowercase()) && !order.contains(name) {
            order.push(name.clone());
            added = true;
        }
    }
    if added || original.order.is_none() {
        plan.files.push((ORDER_FILE.into(), order_bytes(&order)));
    }
    Ok(plan)
}

// ---------------------------------------------------------------------------------------------
// In-file analysis: Markers2 cues/loops, BeatGrid, Serato 5 tempo map (§5)
// ---------------------------------------------------------------------------------------------

use limits::MAX_BLOB;

/// Standard base64, lenient like Serato's own data: whitespace and `=` are skipped, a trailing
/// partial group yields its whole bytes (Serato sometimes writes one character too many, §5.2).
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() > MAX_BLOB * 2 {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            #[allow(clippy::cast_possible_truncation)] // masked to one byte
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The payload of a base64 Serato tag (FLAC / MP4): `application/octet-stream\0`, `\0`,
/// `<name>\0`, then the data.
pub fn unwrap_base64(text: &str, name: &str) -> Option<Vec<u8>> {
    let raw = base64_decode(text)?;
    let head = format!("application/octet-stream\0\0{name}\0");
    raw.strip_prefix(head.as_bytes()).map(<[u8]>::to_vec)
}

fn be_u32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)?.try_into().ok().map(u32::from_be_bytes)
}

fn be_f32(b: &[u8], at: usize) -> Option<f32> {
    b.get(at..at + 4)?.try_into().ok().map(f32::from_be_bytes)
}

fn be_f64(b: &[u8], at: usize) -> Option<f64> {
    b.get(at..at + 8)?.try_into().ok().map(f64::from_be_bytes)
}

/// What `Serato Markers2` holds for us.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Markers {
    pub cues: Vec<SnapCue>,
    /// `BPMLOCK`: the grid is locked in Serato.
    pub grid_locked: Option<bool>,
}

/// Decodes a `Serato Markers2` payload (§5.2): `01 01` + base64 of (`01 01`, entries, `00`).
/// Entries are `NAME\0`, `u32` length, data. Hot cues come with slot, position, color and name;
/// loops with slot, start and end. Unknown entries are skipped. `None` = not a Markers2 payload.
pub fn decode_markers2(payload: &[u8]) -> Option<Markers> {
    let text = payload.strip_prefix(&[1, 1])?;
    let end = text.iter().position(|b| *b == 0).unwrap_or(text.len());
    let inner = base64_decode(std::str::from_utf8(&text[..end]).ok()?)?;
    let body = inner.strip_prefix(&[1, 1])?;
    let mut out = Markers::default();
    let mut i = 0;
    while let Some(nul) = body.get(i..).and_then(|r| r.iter().position(|b| *b == 0)) {
        if nul == 0 || nul > 32 {
            break; // end marker, or garbage
        }
        let kind = &body[i..i + nul];
        let len = usize::try_from(be_u32(body, i + nul + 1)?).ok()?;
        let start = i + nul + 5;
        let data = body.get(start..start.checked_add(len)?)?;
        i = start + len;
        if out.cues.len() >= limits::MAX_CUES_PER_TRACK {
            break;
        }
        match kind {
            b"CUE" => {
                let (Some(&slot), Some(pos)) = (data.get(1), be_u32(data, 2)) else {
                    continue;
                };
                out.cues.push(SnapCue {
                    kind: cf_core::snapshot::CueKind::Hot,
                    slot: Some(slot),
                    start_ms: f64::from(pos),
                    end_ms: None,
                    label: text_at(data, 12),
                    color: rgb_at(data, 7),
                });
            }
            b"LOOP" => {
                let (Some(&slot), Some(a), Some(b)) =
                    (data.get(1), be_u32(data, 2), be_u32(data, 6))
                else {
                    continue;
                };
                if b <= a {
                    continue;
                }
                out.cues.push(SnapCue {
                    kind: cf_core::snapshot::CueKind::Loop,
                    slot: Some(slot),
                    start_ms: f64::from(a),
                    end_ms: Some(f64::from(b)),
                    // Measured on 5.1 (§10.12): `ff ff ff ff`, 0, RGB at 15, locked at 18, name at 19.
                    label: text_at(data, 19),
                    color: rgb_at(data, 15),
                });
            }
            b"BPMLOCK" => out.grid_locked = data.first().map(|b| *b != 0),
            _ => {}
        }
    }
    Some(out)
}

/// Markers2 RGB color at `at`.
fn rgb_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 3)
        .map(|c| u32::from_be_bytes([0, c[0], c[1], c[2]]))
}

/// Markers2 NUL-terminated UTF-8 name at `at`; blank = none.
fn text_at(data: &[u8], at: usize) -> Option<String> {
    let n = data.get(at..)?;
    let n = &n[..n.iter().position(|b| *b == 0).unwrap_or(n.len())];
    let s: String = String::from_utf8_lossy(n)
        .chars()
        .take(limits::MAX_TEXT)
        .collect();
    (!s.trim().is_empty()).then_some(s)
}

/// Latest grid position we accept, in seconds (10 h: longer than any DJ track).
const MAX_POS_S: f64 = 36_000.0;

fn sane_bpm(bpm: f64) -> bool {
    bpm.is_finite() && (20.0..=999.0).contains(&bpm)
}

/// Decodes a legacy `Serato BeatGrid` payload (§5.4): 2 bytes, `u32` count, then markers of
/// 8 bytes (position `f32` s + beats to the next marker; the last: position + BPM `f32`), 1 byte
/// footer. Every marker becomes a grid segment; `beat_in_bar` = 1 (Serato stores no downbeat).
pub fn decode_beatgrid(payload: &[u8]) -> Option<Vec<GridMarker>> {
    let n = usize::try_from(be_u32(payload, 2)?).ok()?;
    if n == 0 || n > limits::MAX_GRID_MARKERS || payload.len() < 6 + 8 * n {
        return None;
    }
    let pos = |k: usize| be_f32(payload, 6 + 8 * k).map(f64::from);
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let p = pos(k)?;
        let bpm = if k + 1 == n {
            f64::from(be_f32(payload, 6 + 8 * k + 4)?)
        } else {
            let beats = f64::from(be_u32(payload, 6 + 8 * k + 4)?);
            let span = pos(k + 1)? - p;
            if span <= 0.0 {
                return None;
            }
            beats * 60.0 / span
        };
        if !p.is_finite() || !(-1.0..MAX_POS_S).contains(&p) || !sane_bpm(bpm) {
            return None;
        }
        out.push(GridMarker {
            pos_ms: p * 1000.0,
            bpm,
            beat_in_bar: 1,
        });
    }
    Some(out)
}

/// Ticks per beat in the tempo map: the only value that puts every segment inside the track on
/// real multi-tempo files (§10.11; 480 runs past the end, 1920 ends far too early).
const TEMPO_TICKS_PER_BEAT: f64 = 960.0;
const TEMPO_SEGMENT: usize = 33;

/// Decodes the Serato 5 `Serato Tempo Map` (Lucid Beatgrids; no public spec, measured on
/// 5.1.0.25, §10.11): header `02 00 00 01`, first beat `f64` s, `u32` segment count, then per
/// segment (33 bytes) start `u64` ticks (960 per beat), BPM `f64`, beat length `f64` (0.25 = a
/// quarter note), `u8` 1, 8 zero bytes. Only that exact layout is accepted; anything else
/// returns `None` so the track keeps no grid instead of a guessed one. A first beat before the
/// file start is moved forward by whole beats (same grid). `beat_in_bar` = 1 (no downbeat info).
pub fn decode_tempo_map(payload: &[u8]) -> Option<Vec<GridMarker>> {
    if payload.get(..4)? != [2, 0, 0, 1] {
        return None;
    }
    let first = be_f64(payload, 4)?;
    let n = usize::try_from(be_u32(payload, 12)?).ok()?;
    if n == 0 || n > limits::MAX_GRID_MARKERS || payload.len() != 16 + TEMPO_SEGMENT * n {
        return None;
    }
    if !first.is_finite() || !(-60.0..MAX_POS_S).contains(&first) {
        return None;
    }
    let mut segs = Vec::with_capacity(n);
    for k in 0..n {
        let at = 16 + TEMPO_SEGMENT * k;
        let tick = u64::from_be_bytes(payload.get(at..at + 8)?.try_into().ok()?);
        let bpm = be_f64(payload, at + 8)?;
        let unit = be_f64(payload, at + 16)?;
        let tail = payload.get(at + 24..at + TEMPO_SEGMENT)?;
        // Anything but a quarter-note beat and the fixed tail is a variant we haven't seen.
        if !sane_bpm(bpm)
            || (unit - 0.25).abs() > f64::EPSILON
            || tail[0] != 1
            || tail[1..] != [0; 8]
        {
            return None;
        }
        if segs.last().is_some_and(|(t, _)| tick <= *t) || (k == 0 && tick != 0) {
            return None;
        }
        segs.push((tick, bpm));
    }
    let mut out = Vec::with_capacity(n);
    let mut t = first;
    for (k, &(tick, bpm)) in segs.iter().enumerate() {
        if t >= MAX_POS_S {
            return None; // beyond any track: corrupt or hostile tick gaps
        }
        out.push(GridMarker {
            pos_ms: t * 1000.0,
            bpm,
            beat_in_bar: 1,
        });
        if let Some(&(next, _)) = segs.get(k + 1) {
            #[allow(clippy::cast_precision_loss)] // tick counts stay far below 2^52
            let beats = (next - tick) as f64 / TEMPO_TICKS_PER_BEAT;
            t += beats * 60.0 / bpm;
        }
    }
    // A first beat before 0 s: step forward by whole beats while still in the first segment.
    if let Some(m0) = out.first().cloned()
        && m0.pos_ms < 0.0
    {
        let beat_ms = 60_000.0 / m0.bpm;
        let shifted = m0.pos_ms + (-m0.pos_ms / beat_ms).ceil() * beat_ms;
        if out.get(1).is_none_or(|m1| shifted < m1.pos_ms) {
            out[0].pos_ms = shifted;
        } else {
            out.remove(0);
        }
    }
    (!out.is_empty()).then_some(out)
}

// ---------------------------------------------------------------------------------------------
// Serato 4/5 SQLite library: version guard and "files in sync" preflight (§10.2, §10.6)
// ---------------------------------------------------------------------------------------------

/// `PRAGMA user_version` values we have proven a round-trip on (SAFE-06): 203 = Serato DJ Pro
/// 5.0–5.1 (fixtures §10.8–10.9). 202 (4.x) stays read-only until its own fixture exists.
pub const SUPPORTED_SCHEMAS: [i64; 1] = [203];

/// What the library database of one location says about its legacy files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryDb {
    pub user_version: i64,
    /// `dbv2_status.autosync_disabled`: Serato won't import our files when set.
    pub autosync_disabled: bool,
    /// `last_seen_dbv2_library`: (file name relative to `_Serato_`, size, MD5).
    pub last_seen: Vec<(String, u64, Vec<u8>)>,
}

/// Removes the temporary copy on every path out.
struct TempCopy(std::path::PathBuf);

impl Drop for TempCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Reads Serato's location database (`root.sqlite` / `location.sqlite`) from a private copy,
/// read-only: the live file is never opened (Serato may hold it, §10.5). `None` = no database.
pub fn read_library_db(path: &Path, temp_dir: &Path) -> Result<Option<LibraryDb>> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(None);
    };
    if !meta.file_type().is_file() {
        return Err(FormatError::Invalid(FMT));
    }
    if meta.len() > limits::MAX_FILE_BYTES {
        return Err(FormatError::TooLarge);
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let copy = TempCopy(temp_dir.join(format!("cf-serato-{}-{nanos}.sqlite", std::process::id())));
    {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        // The copy holds the user's library: readable by the user only.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut out = opts.open(&copy.0)?;
        std::io::copy(
            &mut std::fs::File::open(path)?.take(limits::MAX_FILE_BYTES),
            &mut out,
        )?;
    }
    let db_err = |_| FormatError::Invalid(FMT);
    // SECURITY.md §3: hostile SQLite (a drive's `location.sqlite` is untrusted) is opened
    // read-only and immutable on a private copy, with schema code (views, triggers, functions
    // named in the schema) untrusted, and only real tables are queried.
    let uri = format!("file:{}?mode=ro&immutable=1", sqlite_uri_path(&copy.0));
    let conn = rusqlite::Connection::open_with_flags(
        &uri,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(db_err)?;
    conn.execute_batch("PRAGMA trusted_schema = OFF")
        .map_err(db_err)?;
    let is_table = |name: &str| {
        conn.query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
            [name],
            |r| r.get::<_, i64>(0),
        )
        .is_ok_and(|n| n == 1)
    };
    let user_version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_err)?;
    let autosync_disabled = is_table("dbv2_status")
        && conn
            .query_row(
                "SELECT autosync_disabled FROM dbv2_status LIMIT 1",
                [],
                |r| r.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
            .is_some_and(|v| v != 0);
    let mut last_seen = Vec::new();
    let stmt = if is_table("last_seen_dbv2_library") {
        conn.prepare("SELECT filename, size, md5_hash FROM last_seen_dbv2_library")
            .ok()
    } else {
        None
    };
    if let Some(mut stmt) = stmt {
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })
            .map_err(db_err)?;
        for row in rows.take(limits::MAX_LISTS + 16) {
            let (name, size, md5) = row.map_err(db_err)?;
            last_seen.push((name, u64::try_from(size).unwrap_or(u64::MAX), md5));
        }
    }
    Ok(Some(LibraryDb {
        user_version,
        autosync_disabled,
        last_seen,
    }))
}

/// A file path as the path part of an SQLite `file:` URI: `/` separators, a leading `/` before a
/// Windows drive, and `%`, `?`, `#` and spaces percent-encoded.
fn sqlite_uri_path(path: &Path) -> String {
    let p = path.to_string_lossy().replace('\\', "/");
    let p = if p.as_bytes().get(1) == Some(&b':') {
        format!("/{p}")
    } else {
        p
    };
    let mut out = String::with_capacity(p.len());
    for c in p.chars() {
        match c {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3F"),
            '#' => out.push_str("%23"),
            ' ' => out.push_str("%20"),
            c => out.push(c),
        }
    }
    out
}

/// `Snapshot::version` text for a location: the SQLite schema number, or `dbv2` when only the
/// legacy files exist (Serato DJ 3.x or a drive never opened by 4/5).
pub fn version_text(db: Option<&LibraryDb>) -> String {
    db.map_or_else(|| "dbv2".into(), |d| d.user_version.to_string())
}

/// Every legacy file as (path relative to `_Serato_`, bytes): what a backup must hold.
pub fn entries(files: &Files) -> Vec<(String, &[u8])> {
    let mut out: Vec<(String, &[u8])> = Vec::new();
    if let Some(d) = &files.database {
        out.push((DB_FILE.into(), d));
    }
    if let Some(o) = &files.order {
        out.push((ORDER_FILE.into(), o));
    }
    for (n, b) in &files.crates {
        out.push((format!("{CRATES_DIR}/{n}.crate"), b));
    }
    for (n, b) in &files.smart {
        out.push((format!("{SMART_DIR}/{n}.scrate"), b));
    }
    out
}

pub fn md5(bytes: &[u8]) -> Vec<u8> {
    use md5::Digest as _;
    md5::Md5::digest(bytes).to_vec()
}

/// Legacy files that differ from what Serato last exported or imported (§10.6 step 1): their
/// names relative to `_Serato_`. Empty = in sync, safe to write. A changed file means Serato has
/// an import pending or something else edited the folder: import first, never overwrite it.
pub fn out_of_sync(files: &Files, db: &LibraryDb) -> Vec<String> {
    let current = entries(files);
    let seen: HashMap<String, (u64, &[u8])> = db
        .last_seen
        .iter()
        .map(|(n, s, m)| (n.replace('\\', "/"), (*s, m.as_slice())))
        .collect();
    let mut out = Vec::new();
    for (name, bytes) in &current {
        let same = seen
            .get(name)
            .is_some_and(|(size, hash)| *size == bytes.len() as u64 && md5(bytes) == *hash);
        if !same {
            out.push(name.clone());
        }
    }
    let present: HashSet<&str> = current.iter().map(|(n, _)| n.as_str()).collect();
    out.extend(
        seen.keys()
            .filter(|n| !present.contains(n.as_str()))
            .cloned(),
    );
    out.sort();
    out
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

    fn b64(bytes: &[u8]) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for ch in bytes.chunks(3) {
            let n = ch.iter().fold(0u32, |a, b| (a << 8) | u32::from(*b)) << (8 * (3 - ch.len()));
            for k in 0..=ch.len() {
                s.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            }
        }
        s
    }

    #[test]
    fn decodes_tempo_map_markers2_and_beatgrid() {
        // Bytes from a real Serato 5.1.0.25 FLAC (Alex Keeper - Forever, 118 BPM).
        let tm = [
            0x02, 0, 0, 1, 0x3f, 0xa7, 0x94, 0x7e, 0x80, 0x54, 0xcc, 0xcd, 0, 0, 0, 1, 0, 0, 0, 0,
            0, 0, 0, 0, 0x40, 0x5d, 0x7f, 0xda, 0x4a, 0x55, 0xec, 0x30, 0x3f, 0xd0, 0, 0, 0, 0, 0,
            0, 1, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let g = decode_tempo_map(&tm).unwrap();
        assert!((g[0].bpm - 118.0).abs() < 0.01 && (g[0].pos_ms - 46.06).abs() < 0.1);
        assert!(decode_tempo_map(&tm[..48]).is_none());
        // Two segments: 8 beats (7680 ticks) at 120 BPM = 4 s, then 128 BPM.
        let mut two = vec![2, 0, 0, 1];
        two.extend_from_slice(&(-0.1f64).to_be_bytes());
        two.extend_from_slice(&2u32.to_be_bytes());
        for (tick, bpm) in [(0u64, 120f64), (7680, 128.0)] {
            two.extend_from_slice(&tick.to_be_bytes());
            two.extend_from_slice(&bpm.to_be_bytes());
            two.extend_from_slice(&0.25f64.to_be_bytes());
            two.push(1);
            two.extend_from_slice(&[0; 8]);
        }
        let g = decode_tempo_map(&two).unwrap();
        assert!((g[0].pos_ms - 400.0).abs() < 1e-6 && (g[1].pos_ms - 3900.0).abs() < 1e-6);
        assert!((g[1].bpm - 128.0).abs() < f64::EPSILON);
        let mut raw = b"application/octet-stream\0\0Serato Tempo Map\0".to_vec();
        raw.extend_from_slice(&tm);
        assert_eq!(unwrap_base64(&b64(&raw), "Serato Tempo Map").unwrap(), tm);

        // Markers2: one hot cue in slot 2 at 1500 ms, red, named "Drop"; BPMLOCK on.
        let mut cue = vec![0, 2, 0, 0, 0x05, 0xdc, 0, 0xcc, 0, 0, 0, 0];
        cue.extend_from_slice(b"Drop\0");
        let mut inner = vec![1, 1];
        for (name, data) in [(&b"CUE"[..], cue), (&b"BPMLOCK"[..], vec![1])] {
            inner.extend_from_slice(name);
            inner.push(0);
            inner.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
            inner.extend_from_slice(&data);
        }
        inner.push(0);
        let mut payload = vec![1, 1];
        payload.extend_from_slice(b64(&inner).as_bytes());
        payload.extend_from_slice(&[0; 16]);
        let m = decode_markers2(&payload).unwrap();
        assert_eq!(m.grid_locked, Some(true));
        assert_eq!(m.cues.len(), 1);
        let c = &m.cues[0];
        assert_eq!(
            (c.slot, c.start_ms, c.color),
            (Some(2), 1500.0, Some(0xCC_0000))
        );
        assert_eq!(c.label.as_deref(), Some("Drop"));
        // A length running past the end is refused, not read.
        let mut bad = vec![1, 1];
        bad.extend_from_slice(b64(&[1, 1, b'C', b'U', b'E', 0, 0xff, 0xff, 0, 0]).as_bytes());
        assert!(decode_markers2(&bad).is_none());
        // Real Serato 5.1 FLAC payload (base64 wrapped with a newline): 3 hot cues at 47 ms,
        // red named "teste", orange, blue; one saved loop 7164–11232 ms in Serato's loop blue;
        // grid locked.
        let mut real = vec![1, 1];
        real.extend_from_slice(
            b"AQFDT0xPUgAAAAAEAP///0NVRQAAAAASAAAAAAAvAMwAAAAAdGVzdGUAQ1VFAAAAAA0AAQAA\n\
              AC8AzIgAAAAAQ1VFAAAAAA0AAgAAAC8AAADMAAAATE9PUAAAAAAVAAAAABv8AAAr4P////8A\n\
              J6rhAAAAQlBNTE9DSwAAAAABAQ==",
        );
        let m = decode_markers2(&real).unwrap();
        assert_eq!(m.grid_locked, Some(true));
        let lp = m.cues.iter().find(|c| c.end_ms.is_some()).unwrap();
        assert_eq!(
            (
                lp.slot,
                lp.start_ms,
                lp.end_ms,
                lp.color,
                lp.label.as_deref()
            ),
            (Some(0), 7164.0, Some(11232.0), Some(0x27_AAE1), None)
        );
        let got: Vec<_> = m
            .cues
            .iter()
            .filter(|c| c.end_ms.is_none())
            .map(|c| (c.slot, c.start_ms, c.color, c.label.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                (Some(0), 47.0, Some(0xCC_0000), Some("teste")),
                (Some(1), 47.0, Some(0xCC_8800), None),
                (Some(2), 47.0, Some(0x00_00CC), None),
            ]
        );

        // Legacy BeatGrid: two markers, 32 beats over 16 s = 120 BPM, then 124 BPM.
        let mut bg = vec![1, 0, 0, 0, 0, 2];
        bg.extend_from_slice(&0.5f32.to_be_bytes());
        bg.extend_from_slice(&32u32.to_be_bytes());
        bg.extend_from_slice(&16.5f32.to_be_bytes());
        bg.extend_from_slice(&124f32.to_be_bytes());
        bg.push(0x37);
        let g = decode_beatgrid(&bg).unwrap();
        assert_eq!((g[0].pos_ms, g[0].bpm, g[1].bpm), (500.0, 120.0, 124.0));
        assert!(decode_beatgrid(&bg[..10]).is_none());
    }

    #[test]
    fn guards_names_and_paths() {
        assert_eq!(clean_name("NUL"), "NUL_");
        assert_eq!(clean_name("com1.txt"), "com1.txt_");
        assert_eq!(clean_name("COM¹"), "COM¹_");
        assert_eq!(clean_name("Console"), "Console");
        assert_eq!(clean_name("../a/b:c"), "..-a-b-c");
        assert_eq!(clean_name(".."), "-");
        assert_eq!(clean_name(&"x".repeat(500)).chars().count(), MAX_NAME_CHARS);
        assert!(safe_rel("Music/a.mp3"));
        assert!(!safe_rel("Music/../x.mp3"));
        assert!(!safe_rel("Music\\..\\x.mp3"));
        assert!(!safe_rel("a\0b"));
        assert_eq!(
            sqlite_uri_path(Path::new("C:\\Tmp dir\\a#?%.sqlite")),
            "/C:/Tmp%20dir/a%23%3F%25.sqlite"
        );
    }

    #[test]
    fn colors_keep_serato_shade_for_the_same_label() {
        use cf_core::color::TrackColor;
        // Serato's FF9999 came in as our nearest label; exporting that label changes nothing.
        let mut fields = vec![Rec::text(b"pfil", "a.mp3"), Rec::u32(b"ulbl", 0xFF_9999)];
        let t = SnapTrack {
            color: Some(TrackColor::nearest(0xFF_9999).rgb()),
            ..SnapTrack::default()
        };
        assert!(!apply_fields(&mut fields, &t));
        // Another label is written, and reads back as that label.
        for c in TrackColor::ALL {
            assert_eq!(TrackColor::nearest(serato_shade(c.rgb())), c);
        }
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

    /// Shapes seen in a real Serato DJ Pro 4.0.9 library (schema 202): text with trailing spaces
    /// and a parent crate that exists only in neworder.pref. Writing back what we read must
    /// change no file.
    #[test]
    fn unchanged_export_writes_nothing() {
        let track = encode(&[
            Rec::text(b"ttyp", "mp3"),
            Rec::text(b"pfil", "Music/a.mp3"),
            Rec::text(b"tsng", "Ai que gato Funk "),
            Rec::text(b"tart", "Beyoncé "),
        ])
        .unwrap();
        let db = encode(&[Rec::text(b"vrsn", DB_VERSION), Rec::new(b"otrk", track)]).unwrap();
        let krate = |p: &str| {
            encode(&[
                Rec::text(b"vrsn", CRATE_VERSION),
                Rec::new(b"otrk", encode(&[Rec::text(b"ptrk", p)]).unwrap()),
            ])
            .unwrap()
        };
        let files = Files {
            database: Some(db),
            crates: vec![
                ("Leo%%Hip Hop".into(), krate("Music/a.mp3")),
                ("Leo%%pop".into(), krate("Music/a.mp3")),
            ],
            smart: vec![],
            order: Some(utf16(
                "[begin record]\n[crate]Leo\n[crate]Leo%%pop\n[crate]Leo%%Hip Hop\n[end record]\n",
            )),
        };
        let snap = read(&files, "/").unwrap();
        assert_eq!(snap.tracks[0].artist.as_deref(), Some("Beyoncé"));
        let plan = write(&snap, &files, "/").unwrap();
        let changed: Vec<_> = plan.files.iter().map(|(p, _)| p.as_str()).collect();
        assert!(changed.is_empty(), "no-op export changed {changed:?}");

        // A real edit still lands, and a new parent with its own tracks still gets its file.
        let mut edited = snap.clone();
        edited.tracks[0].artist = Some("Beyoncé Knowles".into());
        edited.playlists.push(SnapNode::Folder {
            name: "New".into(),
            children: vec![
                SnapNode::Playlist {
                    name: "New".into(),
                    entries: vec![snap.tracks[0].external_id.clone()],
                },
                SnapNode::Playlist {
                    name: "Kid".into(),
                    entries: vec![],
                },
            ],
        });
        let plan = write(&edited, &files, "/").unwrap();
        let changed: Vec<_> = plan.files.iter().map(|(p, _)| p.as_str()).collect();
        assert!(changed.contains(&DB_FILE) && changed.contains(&"Subcrates/New.crate"));
        assert_eq!(plan.tracks_updated, 1);
    }

    /// macOS gives Serato NFD paths; our library stores NFC. The same file must update in place,
    /// and crates must name it with Serato's spelling, never as a second track.
    #[test]
    fn nfd_paths_match_our_nfc_paths() {
        let nfd = "Music/Arrependidac\u{327}o.flac";
        let nfc = "Music/Arrependida\u{e7}o.flac";
        let track = encode(&[Rec::text(b"pfil", nfd), Rec::text(b"tsng", "A")]).unwrap();
        let files = Files {
            database: Some(
                encode(&[Rec::text(b"vrsn", DB_VERSION), Rec::new(b"otrk", track)]).unwrap(),
            ),
            ..Files::default()
        };
        let snap = Snapshot {
            tracks: vec![SnapTrack {
                external_id: "1".into(),
                path: Some(format!("/{nfc}")),
                title: Some("B".into()),
                ..SnapTrack::default()
            }],
            playlists: vec![SnapNode::Playlist {
                name: "Forró".into(),
                entries: vec!["1".into()],
            }],
            ..Snapshot::default()
        };
        let plan = write(&snap, &files, "/").unwrap();
        assert_eq!((plan.tracks_added, plan.tracks_updated), (0, 1));
        let (_, krate) = plan
            .files
            .iter()
            .find(|(p, _)| p == "Subcrates/Forró.crate")
            .unwrap();
        let entries = crate_entries(&parse(krate, 100).unwrap()).unwrap();
        assert_eq!(entries, [nfd]);
    }
}

//! Rekordbox XML (SYNC-01): read and write.
//!
//! The file is hostile input (SECURITY.md §3): event reader only, DOCTYPE rejected, bytes read,
//! nesting depth and every collection are capped, text is truncated, nothing here panics.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{self, BufRead, Read, Write};
use std::rc::Rc;
use std::str::FromStr;

use cf_core::snapshot::{
    CueKind, DjApp, GridMarker, SnapCue, SnapNode, SnapTrack, Snapshot, limits,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::error::{FormatError, Result};

const NAME: &str = "Rekordbox";
const MAX_ATTRS: usize = 512;

// ---------------------------------------------------------------------------------------------
// Locations
// ---------------------------------------------------------------------------------------------

/// Everything but unreserved characters, `/` and `:` (the Windows drive colon) is encoded.
const LOCATION_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b':')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// A URI scheme of two or more characters (a single letter is a Windows drive).
fn has_scheme(loc: &str) -> bool {
    loc.split_once(':').is_some_and(|(s, _)| {
        s.len() >= 2
            && s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

fn has_file_scheme(loc: &str) -> bool {
    loc.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}

/// An absolute local path with `/` separators: no NUL, no UNC (`//host`) prefix, no `..`
/// segment. Anything else (relative, UNC, traversal) is dropped by every reader.
pub(crate) fn safe_abs_path(p: &str) -> Option<String> {
    let b = p.as_bytes();
    let absolute = p.starts_with('/')
        || (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'/');
    if !absolute || p.starts_with("//") || p.contains('\0') || p.split('/').any(|s| s == "..") {
        return None;
    }
    Some(p.to_owned())
}

/// `file://localhost/C:/x%20y.mp3` -> `C:/x y.mp3`; `file://localhost/Users/a.mp3` ->
/// `/Users/a.mp3`. `None` for non-file schemes, remote hosts (UNC), bad UTF-8 or NUL.
pub fn location_to_path(loc: &str) -> Option<String> {
    if !has_file_scheme(loc) {
        return None;
    }
    let rest = loc.get(5..)?.strip_prefix("//")?;
    let slash = rest.find('/')?;
    let (host, path) = rest.split_at(slash);
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    let decoded = percent_decode_str(path).decode_utf8().ok()?;
    if decoded.contains('\0') {
        return None;
    }
    let decoded = decoded.replace('\\', "/");
    let b = decoded.as_bytes();
    // "/C:/x" -> "C:/x"
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return decoded.get(1..).and_then(safe_abs_path);
    }
    safe_abs_path(&decoded)
}

/// Inverse of [`location_to_path`]: `C:/x y.mp3` -> `file://localhost/C:/x%20y.mp3`.
pub fn path_to_location(path: &str) -> String {
    let p = path.replace('\\', "/");
    // A drive path ("C:/x") needs the leading slash; a mac path already has it.
    let lead = if p.starts_with('/') { "" } else { "/" };
    format!(
        "file://localhost{lead}{}",
        utf8_percent_encode(&p, LOCATION_SET)
    )
}

// ---------------------------------------------------------------------------------------------
// Dates and numbers
// ---------------------------------------------------------------------------------------------

/// Days since 1970-01-01 for a proleptic Gregorian date (Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

const DAY_MS: i64 = 86_400_000;

/// `yyyy-mm-dd` (a time suffix is ignored) -> UTC epoch ms.
fn parse_date(s: &str) -> Option<i64> {
    let date = s.trim().get(..10)?;
    let mut it = date.split(['-', '/']);
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1..=9999).contains(&y) {
        return None;
    }
    Some(days_from_civil(y, m, d) * DAY_MS)
}

fn format_date(ms: i64) -> String {
    let (y, m, d) = civil_from_days(ms.div_euclid(DAY_MS));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Rounds a finite float to `i64` (saturating).
fn round_i64(x: f64) -> i64 {
    #[allow(clippy::cast_possible_truncation)] // saturating float->int cast; caller checks finite
    let v = x.round() as i64;
    v
}

fn secs_to_ms(v: &str) -> Option<f64> {
    let s: f64 = v.trim().parse().ok()?;
    s.is_finite().then_some(s * 1000.0)
}

fn parse_color(v: &str) -> Option<u32> {
    let t = v.trim();
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .or_else(|| t.strip_prefix('#'))
        .unwrap_or(t);
    u32::from_str_radix(t, 16).ok().map(|c| c & 0x00FF_FFFF)
}

fn clip(mut s: String) -> String {
    if s.len() > limits::MAX_TEXT && s.chars().count() > limits::MAX_TEXT {
        s = s.chars().take(limits::MAX_TEXT).collect();
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Reader
// ---------------------------------------------------------------------------------------------

/// `BufRead` wrapper that fails once more than `max` bytes were consumed.
pub(crate) struct Limited<R> {
    inner: R,
    read: u64,
    max: u64,
    hit: Rc<Cell<bool>>,
}

impl<R> Limited<R> {
    /// Wraps `inner`; `hit` is set when the cap was exceeded, so the caller can tell that
    /// I/O error from a real one.
    pub(crate) fn new(inner: R, max: u64, hit: Rc<Cell<bool>>) -> Self {
        Self {
            inner,
            read: 0,
            max,
            hit,
        }
    }

    fn over(&self) -> io::Result<()> {
        if self.read > self.max {
            self.hit.set(true);
            return Err(io::Error::other("size limit"));
        }
        Ok(())
    }
}

impl<R: Read> Read for Limited<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.over()?;
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        Ok(n)
    }
}

impl<R: BufRead> BufRead for Limited<R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.over()?;
        self.inner.fill_buf()
    }
    fn consume(&mut self, amt: usize) {
        self.read += amt as u64;
        self.inner.consume(amt);
    }
}

struct Attrs(Vec<(String, String)>);

impl Attrs {
    fn from(e: &BytesStart<'_>) -> Result<Self> {
        let mut out = Vec::new();
        for a in e.attributes() {
            let a = a.map_err(|_| FormatError::Invalid(NAME))?;
            if out.len() >= MAX_ATTRS {
                return Err(FormatError::TooMany);
            }
            let key = a.key.as_ref().to_owned();
            let val = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_| FormatError::Invalid(NAME))?;
            out.push((key, clip(val.into_owned())));
        }
        Ok(Self(out))
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
    }
    fn text(&self, k: &str) -> Option<String> {
        self.get(k).filter(|v| !v.is_empty()).map(str::to_owned)
    }
    fn num<T: FromStr>(&self, k: &str) -> Option<T> {
        self.get(k).and_then(|v| v.trim().parse().ok())
    }
}

struct NodeBuilder {
    name: String,
    folder: bool,
    children: Vec<SnapNode>,
    entries: Vec<String>,
}

#[derive(Default)]
struct Parser {
    snap: Snapshot,
    stack: Vec<String>,
    current: Option<SnapTrack>,
    nodes: Vec<NodeBuilder>,
    entry_count: usize,
    node_count: usize,
    saw_root: bool,
}

fn track_from(a: &Attrs) -> SnapTrack {
    let mut t = SnapTrack {
        external_id: a.get("TrackID").unwrap_or_default().to_owned(),
        title: a.text("Name"),
        artist: a.text("Artist"),
        remixer: a.text("Remixer"),
        album: a.text("Album"),
        label: a.text("Label"),
        genre: a.text("Genre"),
        composer: a.text("Composer"),
        grouping: a.text("Grouping"),
        comment: a.text("Comments"),
        mix: a.text("Mix"),
        year: a.num("Year").filter(|y| *y > 0),
        track_no: a.num("TrackNumber").filter(|n| *n > 0),
        disc_no: a.num("DiscNumber").filter(|n| *n > 0),
        bpm: a
            .num::<f64>("AverageBpm")
            .filter(|b| b.is_finite() && *b > 0.0),
        key: a.text("Tonality"),
        play_count: a.num("PlayCount"),
        bitrate: a.num("BitRate").filter(|n| *n > 0),
        sample_rate: a.num("SampleRate").filter(|n| *n > 0),
        file_size: a.num("Size").filter(|n| *n >= 0),
        kind: a.text("Kind"),
        ..SnapTrack::default()
    };
    t.duration_ms = a
        .get("TotalTime")
        .and_then(secs_to_ms)
        .filter(|d| *d >= 0.0);
    t.date_added_ms = a.get("DateAdded").and_then(parse_date);
    t.color = a.get("Colour").and_then(parse_color);
    t.rating = a.num::<u32>("Rating").map(|r| {
        let stars = (f64::from(r) / 51.0).round().min(5.0);
        u8::try_from(round_i64(stars)).unwrap_or(5)
    });
    if let Some(loc) = a.get("Location").filter(|l| !l.is_empty()) {
        if has_file_scheme(loc) {
            t.path = location_to_path(loc);
        } else if has_scheme(loc) {
            t.stream_uri = Some(loc.to_owned());
        } else {
            t.path = safe_abs_path(&loc.replace('\\', "/"));
        }
    }
    t
}

fn cue_from(a: &Attrs) -> Option<SnapCue> {
    let ty: i32 = a.num("Type").unwrap_or(0);
    let num: i32 = a.num("Num").unwrap_or(-1);
    let slot = u8::try_from(num).ok();
    let kind = match ty {
        0 if slot.is_some() => CueKind::Hot,
        0 => CueKind::Memory,
        1 => CueKind::FadeIn,
        2 => CueKind::FadeOut,
        3 => CueKind::Load,
        4 => CueKind::Loop,
        _ => return None,
    };
    let rgb = |k: &str| a.num::<u8>(k).map(u32::from);
    let color = match (rgb("Red"), rgb("Green"), rgb("Blue")) {
        (Some(r), Some(g), Some(b)) => Some(r << 16 | g << 8 | b),
        _ => None,
    };
    let start_ms = a.get("Start").and_then(secs_to_ms)?;
    Some(SnapCue {
        kind,
        slot: if matches!(kind, CueKind::Hot | CueKind::Loop) {
            slot
        } else {
            None
        },
        start_ms,
        end_ms: if kind == CueKind::Loop {
            a.get("End").and_then(secs_to_ms)
        } else {
            None
        },
        label: a.text("Name"),
        color,
    })
}

impl Parser {
    fn open(&mut self, e: &BytesStart<'_>, empty: bool) -> Result<()> {
        if self.stack.len() >= limits::MAX_DEPTH {
            return Err(FormatError::TooDeep);
        }
        let name = e.name().as_ref().to_owned();
        if self.stack.is_empty() {
            if name != "DJ_PLAYLISTS" || self.saw_root {
                return Err(FormatError::Invalid(NAME));
            }
            self.saw_root = true;
        }
        match name.as_str() {
            "PRODUCT" if self.stack.len() == 1 => {
                self.snap.version = Attrs::from(e)?.text("Version");
            }
            "TRACK" if self.nodes.is_empty() => {
                if self.snap.tracks.len() >= limits::MAX_TRACKS {
                    return Err(FormatError::TooMany);
                }
                self.current = Some(track_from(&Attrs::from(e)?));
                if empty {
                    self.finish_track();
                }
            }
            "TRACK" => {
                let a = Attrs::from(e)?;
                if let (Some(n), Some(key)) = (self.nodes.last_mut(), a.text("Key")) {
                    self.entry_count += 1;
                    if self.entry_count > limits::MAX_PLAYLIST_ENTRIES {
                        return Err(FormatError::TooMany);
                    }
                    n.entries.push(key);
                }
            }
            "TEMPO" => {
                if let Some(t) = self.current.as_mut() {
                    let a = Attrs::from(e)?;
                    if t.grid.len() >= limits::MAX_GRID_MARKERS {
                        return Err(FormatError::TooMany);
                    }
                    let bpm = a.num::<f64>("Bpm").filter(|b| b.is_finite() && *b > 0.0);
                    let pos = a.get("Inizio").and_then(secs_to_ms);
                    if let (Some(bpm), Some(pos_ms)) = (bpm, pos) {
                        let beat = a.num::<u8>("Battito").unwrap_or(1).clamp(1, 4);
                        t.grid.push(GridMarker {
                            pos_ms,
                            bpm,
                            beat_in_bar: beat,
                        });
                    }
                }
            }
            "POSITION_MARK" => {
                if let Some(t) = self.current.as_mut() {
                    let a = Attrs::from(e)?;
                    if t.cues.len() >= limits::MAX_CUES_PER_TRACK {
                        return Err(FormatError::TooMany);
                    }
                    if let Some(c) = cue_from(&a) {
                        t.cues.push(c);
                    }
                }
            }
            "NODE" => {
                self.node_count += 1;
                if self.node_count > limits::MAX_LISTS {
                    return Err(FormatError::TooMany);
                }
                let a = Attrs::from(e)?;
                self.nodes.push(NodeBuilder {
                    name: a.get("Name").unwrap_or_default().to_owned(),
                    folder: a.get("Type") == Some("0"),
                    children: Vec::new(),
                    entries: Vec::new(),
                });
                if empty {
                    self.finish_node();
                }
            }
            _ => {}
        }
        if !empty {
            self.stack.push(name);
        }
        Ok(())
    }

    fn finish_track(&mut self) {
        if let Some(t) = self.current.take() {
            self.snap.tracks.push(t);
        }
    }

    fn finish_node(&mut self) {
        let Some(b) = self.nodes.pop() else { return };
        let top_root = self.nodes.is_empty() && b.folder && b.name == "ROOT";
        if top_root {
            self.snap.playlists.extend(b.children);
            return;
        }
        let node = if b.folder {
            SnapNode::Folder {
                name: b.name,
                children: b.children,
            }
        } else {
            SnapNode::Playlist {
                name: b.name,
                entries: b.entries,
            }
        };
        match self.nodes.last_mut() {
            Some(parent) => parent.children.push(node),
            None => self.snap.playlists.push(node),
        }
    }

    fn close(&mut self, name: &str) {
        self.stack.pop();
        match name {
            "TRACK" => self.finish_track(),
            "NODE" => self.finish_node(),
            _ => {}
        }
    }
}

/// Reads a Rekordbox XML export (`DJ_PLAYLISTS`).
pub fn read(r: impl BufRead) -> Result<Snapshot> {
    read_limited(r, limits::MAX_FILE_BYTES)
}

fn read_limited(r: impl BufRead, max_bytes: u64) -> Result<Snapshot> {
    let hit = Rc::new(Cell::new(false));
    let limited = Limited::new(r, max_bytes, Rc::clone(&hit));
    let mut reader = Reader::from_reader(limited);
    let mut p = Parser::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let ev = match reader.read_event_into(&mut buf) {
            Ok(ev) => ev,
            Err(_) if hit.get() => return Err(FormatError::TooLarge),
            Err(quick_xml::Error::Io(e)) => return Err(FormatError::Io(io::Error::from(e.kind()))),
            Err(_) => return Err(FormatError::Invalid(NAME)),
        };
        match ev {
            Event::DocType(_) => return Err(FormatError::Doctype),
            Event::Start(e) => p.open(&e, false)?,
            Event::Empty(e) => p.open(&e, true)?,
            Event::End(e) => p.close(e.name().as_ref()),
            Event::Eof => break,
            _ => {}
        }
    }
    if !p.saw_root || !p.stack.is_empty() {
        return Err(FormatError::Invalid(NAME));
    }
    p.snap.app = Some(DjApp::Rekordbox);
    Ok(p.snap)
}

// ---------------------------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------------------------

/// Escapes for an XML attribute and drops characters XML 1.0 cannot carry.
fn esc(s: &str) -> String {
    let clean: String = s
        .chars()
        .filter(|c| {
            matches!(c, '\t' | '\n' | '\r') || (*c >= ' ' && *c != '\u{FFFE}' && *c != '\u{FFFF}')
        })
        .collect();
    quick_xml::escape::escape(clean).into_owned()
}

struct Tag(String);

impl Tag {
    fn new(name: &str) -> Self {
        Self(format!("<{name}"))
    }
    fn s(mut self, k: &str, v: Option<&str>) -> Self {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            let _ = write!(self.0, " {k}=\"{}\"", esc(v));
        }
        self
    }
    fn v(mut self, k: &str, v: &str) -> Self {
        let _ = write!(self.0, " {k}=\"{}\"", esc(v));
        self
    }
    fn n<T: std::fmt::Display>(self, k: &str, v: Option<T>) -> Self {
        match v {
            Some(v) => self.v(k, &v.to_string()),
            None => self,
        }
    }
}

fn secs(ms: f64) -> String {
    format!("{:.3}", ms / 1000.0)
}

/// Assigns each track a unique numeric `TrackID`: its own id when numeric and free, else the
/// next unused number.
fn assign_ids(snap: &Snapshot) -> (Vec<u64>, HashMap<&str, u64>) {
    let mut used = HashSet::new();
    let mut ids: Vec<Option<u64>> = Vec::with_capacity(snap.tracks.len());
    for t in &snap.tracks {
        let id = t
            .external_id
            .parse::<u64>()
            .ok()
            .filter(|id| used.insert(*id));
        ids.push(id);
    }
    let mut next = 1_u64;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(id.unwrap_or_else(|| {
            while used.contains(&next) {
                next += 1;
            }
            used.insert(next);
            next
        }));
    }
    let mut map = HashMap::new();
    for (t, id) in snap.tracks.iter().zip(&out) {
        map.entry(t.external_id.as_str()).or_insert(*id);
    }
    (out, map)
}

fn write_track(out: &mut String, t: &SnapTrack, id: u64) {
    let tag = Tag::new("TRACK")
        .v("TrackID", &id.to_string())
        .s("Name", t.title.as_deref())
        .s("Artist", t.artist.as_deref())
        .s("Composer", t.composer.as_deref())
        .s("Album", t.album.as_deref())
        .s("Grouping", t.grouping.as_deref())
        .s("Genre", t.genre.as_deref())
        .s("Kind", t.kind.as_deref())
        .n("Size", t.file_size)
        .n(
            "TotalTime",
            t.duration_ms
                .filter(|d| d.is_finite())
                .map(|d| round_i64(d / 1000.0)),
        )
        .n("DiscNumber", t.disc_no)
        .n("TrackNumber", t.track_no)
        .n("Year", t.year)
        .s(
            "AverageBpm",
            t.bpm
                .filter(|b| b.is_finite())
                .map(|b| format!("{b:.2}"))
                .as_deref(),
        )
        .s("DateAdded", t.date_added_ms.map(format_date).as_deref())
        .n("BitRate", t.bitrate)
        .n("SampleRate", t.sample_rate)
        .s("Comments", t.comment.as_deref())
        .n("PlayCount", t.play_count)
        .n("Rating", t.rating.map(|r| u32::from(r.min(5)) * 51))
        .s(
            "Location",
            t.path
                .as_deref()
                .map(path_to_location)
                .or_else(|| t.stream_uri.clone())
                .as_deref(),
        )
        .s("Remixer", t.remixer.as_deref())
        .s("Tonality", t.key.as_deref())
        .s("Label", t.label.as_deref())
        .s("Mix", t.mix.as_deref())
        .s(
            "Colour",
            t.color
                .map(|c| format!("0x{:06X}", c & 0x00FF_FFFF))
                .as_deref(),
        );
    out.push_str(&tag.0);
    if t.grid.is_empty() && t.cues.is_empty() {
        out.push_str("/>\n");
        return;
    }
    out.push_str(">\n");
    for g in &t.grid {
        let tempo = Tag::new("TEMPO")
            .v("Inizio", &secs(g.pos_ms))
            .v("Bpm", &format!("{:.2}", g.bpm))
            .v("Metro", "4/4")
            .v("Battito", &g.beat_in_bar.clamp(1, 4).to_string());
        let _ = writeln!(out, "      {}/>", tempo.0);
    }
    for c in &t.cues {
        let (ty, hot) = match c.kind {
            CueKind::Hot | CueKind::Memory => (0, c.kind == CueKind::Hot),
            CueKind::FadeIn => (1, false),
            CueKind::FadeOut => (2, false),
            CueKind::Load => (3, false),
            CueKind::Loop => (4, c.slot.is_some()),
        };
        let num = if hot {
            c.slot.map_or(-1, i32::from)
        } else {
            -1
        };
        let mut m = Tag::new("POSITION_MARK")
            .v("Name", c.label.as_deref().unwrap_or_default())
            .v("Type", &ty.to_string())
            .v("Start", &secs(c.start_ms))
            .n(
                "End",
                c.end_ms.filter(|_| c.kind == CueKind::Loop).map(secs),
            )
            .v("Num", &num.to_string());
        if let Some(rgb) = c.color {
            m = m
                .v("Red", &((rgb >> 16) & 0xFF).to_string())
                .v("Green", &((rgb >> 8) & 0xFF).to_string())
                .v("Blue", &(rgb & 0xFF).to_string());
        }
        let _ = writeln!(out, "      {}/>", m.0);
    }
    out.push_str("    </TRACK>\n");
}

fn write_node(
    out: &mut String,
    node: &SnapNode,
    depth: usize,
    map: &HashMap<&str, u64>,
) -> Result<()> {
    if depth > limits::MAX_DEPTH {
        return Err(FormatError::TooDeep);
    }
    let pad = "  ".repeat(depth + 2);
    match node {
        SnapNode::Folder { name, children } => {
            let tag = Tag::new("NODE")
                .v("Type", "0")
                .v("Name", name)
                .v("Count", &children.len().to_string());
            let _ = writeln!(out, "{pad}{}>", tag.0);
            for c in children {
                write_node(out, c, depth + 1, map)?;
            }
            let _ = writeln!(out, "{pad}</NODE>");
        }
        SnapNode::Playlist { name, entries } => {
            let ids: Vec<u64> = entries
                .iter()
                .filter_map(|e| map.get(e.as_str()).copied())
                .collect();
            let tag = Tag::new("NODE")
                .v("Name", name)
                .v("Type", "1")
                .v("KeyType", "0")
                .v("Entries", &ids.len().to_string());
            let _ = writeln!(out, "{pad}{}>", tag.0);
            for id in ids {
                let _ = writeln!(out, "{pad}  <TRACK Key=\"{id}\"/>");
            }
            let _ = writeln!(out, "{pad}</NODE>");
        }
    }
    Ok(())
}

/// Writes `DJ_PLAYLISTS` 1.0.0 as rekordbox imports it (Preferences > Advanced > Database > XML).
pub fn write(snap: &Snapshot, w: impl Write) -> Result<()> {
    let mut w = io::BufWriter::new(w);
    let (ids, map) = assign_ids(snap);
    let mut head = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<DJ_PLAYLISTS Version=\"1.0.0\">\n",
    );
    head.push_str("  <PRODUCT Name=\"CrateForge\" Version=\"1.0.0\" Company=\"CrateForge\"/>\n");
    let _ = writeln!(head, "  <COLLECTION Entries=\"{}\">", snap.tracks.len());
    w.write_all(head.as_bytes())?;
    let mut s = String::new();
    for (t, id) in snap.tracks.iter().zip(&ids) {
        s.clear();
        s.push_str("    ");
        write_track(&mut s, t, *id);
        w.write_all(s.as_bytes())?;
    }
    let mut pl = String::from("  </COLLECTION>\n  <PLAYLISTS>\n");
    let _ = writeln!(
        pl,
        "    <NODE Type=\"0\" Name=\"ROOT\" Count=\"{}\">",
        snap.playlists.len()
    );
    for n in &snap.playlists {
        write_node(&mut pl, n, 1, &map)?;
    }
    pl.push_str("    </NODE>\n  </PLAYLISTS>\n</DJ_PLAYLISTS>\n");
    w.write_all(pl.as_bytes())?;
    w.flush()?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    const FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<DJ_PLAYLISTS Version="1.0.0">
  <PRODUCT Name="rekordbox" Version="6.7.4" Company="AlphaTheta"/>
  <COLLECTION Entries="3">
    <TRACK TrackID="11" Name="A &amp; B &lt;x&gt;" Artist="Ana" Genre="House" Kind="MP3 File" Size="1234" TotalTime="300" Year="2020" AverageBpm="124.00" DateAdded="2023-04-05" BitRate="320" SampleRate="44100" Comments="hi" PlayCount="3" Rating="153" Location="file://localhost/C:/Music/a%20b%23.mp3" Tonality="8A" Label="L" Mix="Original" Colour="0xFF007F">
      <TEMPO Inizio="0.025" Bpm="124.00" Metro="4/4" Battito="1"/>
      <TEMPO Inizio="60.500" Bpm="125.50" Metro="4/4" Battito="3"/>
      <POSITION_MARK Name="Drop" Type="0" Start="12.345" Num="2" Red="255" Green="0" Blue="10"/>
      <POSITION_MARK Name="" Type="0" Start="1.000" Num="-1"/>
      <POSITION_MARK Name="L" Type="4" Start="20.000" End="28.000" Num="-1"/>
    </TRACK>
    <TRACK TrackID="12" Name="Streamed" Location="spotify:track:abc"/>
    <TRACK TrackID="x" Name="Mac" Location="file://localhost/Users/me/M%C3%BAsica.mp3"/>
  </COLLECTION>
  <PLAYLISTS>
    <NODE Type="0" Name="ROOT" Count="2">
      <NODE Name="Set" Type="1" KeyType="0" Entries="3">
        <TRACK Key="11"/><TRACK Key="12"/><TRACK Key="11"/>
      </NODE>
      <NODE Type="0" Name="Folder" Count="1">
        <NODE Name="Inner" Type="1" KeyType="0" Entries="0"/>
      </NODE>
    </NODE>
  </PLAYLISTS>
</DJ_PLAYLISTS>"#;

    #[test]
    fn reads_fixture() {
        let s = read(FIXTURE.as_bytes()).unwrap();
        assert_eq!(s.app, Some(DjApp::Rekordbox));
        assert_eq!(s.version.as_deref(), Some("6.7.4"));
        assert_eq!(s.tracks.len(), 3);
        let t = &s.tracks[0];
        assert_eq!(t.title.as_deref(), Some("A & B <x>"));
        assert_eq!(t.path.as_deref(), Some("C:/Music/a b#.mp3"));
        assert_eq!(t.rating, Some(3));
        assert_eq!(t.color, Some(0x00FF_007F));
        assert_eq!(t.duration_ms, Some(300_000.0));
        assert_eq!(t.date_added_ms, Some(1_680_652_800_000));
        assert_eq!(t.grid.len(), 2);
        assert_eq!(t.grid[1].beat_in_bar, 3);
        assert_eq!(t.cues.len(), 3);
        assert_eq!(t.cues[0].kind, CueKind::Hot);
        assert_eq!(t.cues[0].slot, Some(2));
        assert_eq!(t.cues[1].kind, CueKind::Memory);
        assert_eq!(t.cues[2].kind, CueKind::Loop);
        assert_eq!(t.cues[2].end_ms, Some(28_000.0));
        assert!(s.tracks[1].path.is_none());
        assert_eq!(s.tracks[1].stream_uri.as_deref(), Some("spotify:track:abc"));
        assert_eq!(s.tracks[2].path.as_deref(), Some("/Users/me/Música.mp3"));
        assert_eq!(s.playlists.len(), 2);
    }

    #[test]
    fn round_trips() {
        let a = read(FIXTURE.as_bytes()).unwrap();
        let mut out = Vec::new();
        write(&a, &mut out).unwrap();
        let b = read(out.as_slice()).unwrap();
        assert_eq!(a.tracks.len(), b.tracks.len());
        // The non-numeric id "x" is renumbered; compare everything else and the playlists.
        for (x, y) in a.tracks.iter().zip(&b.tracks) {
            let mut x = x.clone();
            x.external_id = y.external_id.clone();
            assert_eq!(&x, y);
        }
        assert_eq!(a.playlists, b.playlists);
    }

    #[test]
    fn rejects_doctype() {
        let x = "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY a \"b\">]><DJ_PLAYLISTS/>";
        assert!(matches!(read(x.as_bytes()), Err(FormatError::Doctype)));
    }

    #[test]
    fn rejects_deep_nesting() {
        let mut x = String::from("<DJ_PLAYLISTS>");
        for _ in 0..70 {
            x.push_str("<NODE Type=\"0\" Name=\"f\">");
        }
        assert!(matches!(read(x.as_bytes()), Err(FormatError::TooDeep)));
    }

    #[test]
    fn rejects_oversize_and_garbage() {
        let r = read_limited(FIXTURE.as_bytes(), 100);
        assert!(matches!(r, Err(FormatError::TooLarge)));
        assert!(matches!(read(&b"<x/>"[..]), Err(FormatError::Invalid(_))));
        assert!(read(&b"<DJ_PLAYLISTS><a></b></DJ_PLAYLISTS>"[..]).is_err());
    }

    #[test]
    fn locations() {
        assert_eq!(
            location_to_path("file://localhost/C:/x%20y.mp3").as_deref(),
            Some("C:/x y.mp3")
        );
        assert_eq!(
            location_to_path("file:///Users/a/b.mp3").as_deref(),
            Some("/Users/a/b.mp3")
        );
        assert_eq!(location_to_path("file://server/share/a.mp3"), None);
        assert_eq!(location_to_path("https://x/y.mp3"), None);
        assert_eq!(location_to_path("file://localhost/a%00b"), None);
        for p in [
            "C:/x y.mp3",
            "/Users/a#b/Música [1].mp3",
            "D:/100% & more.flac",
        ] {
            assert_eq!(location_to_path(&path_to_location(p)).as_deref(), Some(p));
        }
        assert_eq!(
            path_to_location("C:/x y.mp3"),
            "file://localhost/C:/x%20y.mp3"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(parse_date("1970-01-01"), Some(0));
        assert_eq!(format_date(1_680_652_800_000), "2023-04-05");
        assert_eq!(
            parse_date("2024-02-29").map(format_date).as_deref(),
            Some("2024-02-29")
        );
        assert_eq!(parse_date("2024-13-01"), None);
    }
}

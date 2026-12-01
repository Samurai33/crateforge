//! M3U / M3U8 playlists (SYNC-21): read into a one-playlist snapshot, write ours.
//!
//! Hostile input: whole file capped, lines capped, entries capped; entries whose path has a
//! `..` segment, a NUL or a UNC (`//host`) prefix, or that are relative without a base folder,
//! are skipped.

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};

use cf_core::snapshot::{SnapNode, SnapTrack, Snapshot, limits};

use crate::error::{FormatError, Result};
use crate::rekordbox::location_to_path;

const MAX_LINE: u64 = 32 * 1024;

fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/')
}

/// Joins a relative path to `base`, dropping `.` segments; `None` when it has `..` or NUL.
fn resolve(path: &str, base: Option<&str>) -> Option<String> {
    if path.contains('\0') {
        return None;
    }
    let norm = path.replace('\\', "/");
    // `//host/share` (UNC) is never opened: it would send credentials to a hostile host.
    if norm.starts_with("//") || norm.split('/').any(|seg| seg == "..") {
        return None;
    }
    let kept: Vec<&str> = norm.split('/').filter(|s| *s != ".").collect();
    let mut joined = kept.join("/");
    if norm.starts_with('/') && !joined.starts_with('/') {
        joined.insert(0, '/');
    }
    let resolved = if is_absolute(&joined) {
        joined
    } else {
        let base = base?.replace('\\', "/");
        format!("{}/{}", base.trim_end_matches('/'), joined)
    };
    (!resolved.starts_with("//")).then_some(resolved)
}

/// Reads one line (without the length cap leaking memory). `Ok(false)` at end of input; an
/// over-long line is skipped and returned empty.
fn read_line(input: &mut impl BufRead, buf: &mut Vec<u8>) -> Result<bool> {
    buf.clear();
    let read = input.by_ref().take(MAX_LINE + 1).read_until(b'\n', buf)?;
    if read == 0 {
        return Ok(false);
    }
    if buf.len() as u64 > MAX_LINE && !buf.ends_with(b"\n") {
        buf.clear();
        let mut skip = Vec::new();
        loop {
            skip.clear();
            let n = input.by_ref().take(MAX_LINE).read_until(b'\n', &mut skip)?;
            if n == 0 || skip.ends_with(b"\n") {
                break;
            }
        }
    }
    Ok(true)
}

fn is_file_url(line: &str) -> bool {
    line.get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
}

/// Reads an M3U/M3U8 playlist. Relative paths are resolved against `base_dir` (the playlist's
/// folder).
pub fn read(input: impl BufRead, base_dir: Option<&str>) -> Result<Snapshot> {
    let mut input = input.take(limits::MAX_FILE_BYTES + 1);
    let mut buf = Vec::new();
    let mut total = 0_u64;
    let mut name = String::new();
    let mut pending: Option<(Option<f64>, String)> = None;
    let mut tracks: Vec<SnapTrack> = Vec::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();
    let mut entries: Vec<String> = Vec::new();
    while read_line(&mut input, &mut buf)? {
        total += buf.len() as u64;
        if total > limits::MAX_FILE_BYTES {
            return Err(FormatError::TooLarge);
        }
        let text = String::from_utf8_lossy(&buf);
        let line = text.trim_start_matches('\u{feff}').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            if let Some(title) = rest.strip_prefix("PLAYLIST:") {
                name = title.trim().chars().take(limits::MAX_TEXT).collect();
            } else if let Some(info) = rest.strip_prefix("EXTINF:") {
                let (dur, title) = info.split_once(',').unwrap_or((info, ""));
                let secs = dur
                    .split_whitespace()
                    .next()
                    .and_then(|d| d.parse::<f64>().ok());
                pending = Some((
                    secs.filter(|s| s.is_finite() && *s > 0.0),
                    title.trim().to_owned(),
                ));
            }
            continue;
        }
        let info = pending.take();
        let stream = line.contains("://") && !is_file_url(line);
        let path = if stream {
            None
        } else if is_file_url(line) {
            location_to_path(line).and_then(|p| resolve(&p, base_dir))
        } else {
            resolve(line, base_dir)
        };
        let key = if stream {
            Some(line.to_owned())
        } else {
            path.clone()
        };
        let Some(key) = key else { continue };
        if entries.len() >= limits::MAX_PLAYLIST_ENTRIES {
            return Err(FormatError::TooMany);
        }
        let idx = if let Some(i) = by_key.get(&key) {
            *i
        } else {
            if tracks.len() >= limits::MAX_TRACKS {
                return Err(FormatError::TooMany);
            }
            tracks.push(new_track(tracks.len() + 1, &key, path, info));
            by_key.insert(key, tracks.len() - 1);
            tracks.len() - 1
        };
        if let Some(track) = tracks.get(idx) {
            entries.push(track.external_id.clone());
        }
    }
    Ok(Snapshot {
        tracks,
        playlists: vec![SnapNode::Playlist { name, entries }],
        ..Snapshot::default()
    })
}

fn new_track(
    number: usize,
    key: &str,
    path: Option<String>,
    info: Option<(Option<f64>, String)>,
) -> SnapTrack {
    let mut track = SnapTrack {
        external_id: number.to_string(),
        ..SnapTrack::default()
    };
    match path {
        Some(p) => track.path = Some(p),
        None => track.stream_uri = Some(key.chars().take(limits::MAX_TEXT).collect()),
    }
    if let Some((secs, title)) = info {
        track.duration_ms = secs.map(|s| s * 1000.0);
        let title: String = title.chars().take(limits::MAX_TEXT).collect();
        match title.split_once(" - ") {
            Some((artist, song)) => {
                track.artist = Some(artist.trim().to_owned());
                track.title = Some(song.trim().to_owned());
            }
            None if !title.is_empty() => track.title = Some(title),
            None => {}
        }
    }
    track
}

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// Writes an extended M3U8 (UTF-8) with absolute paths.
pub fn write(name: &str, tracks: &[SnapTrack], mut out: impl Write) -> Result<()> {
    writeln!(out, "#EXTM3U")?;
    if !name.is_empty() {
        writeln!(out, "#PLAYLIST:{}", one_line(name))?;
    }
    for track in tracks {
        let Some(loc) = track.path.as_deref().or(track.stream_uri.as_deref()) else {
            continue;
        };
        let secs = track
            .duration_ms
            .filter(|d| d.is_finite() && *d > 0.0)
            .map_or_else(|| "-1".to_owned(), |d| format!("{:.0}", d / 1000.0));
        let title = match (track.artist.as_deref(), track.title.as_deref()) {
            (Some(a), Some(t)) => format!("{a} - {t}"),
            (None, Some(t)) => t.to_owned(),
            (Some(a), None) => a.to_owned(),
            (None, None) => String::new(),
        };
        writeln!(out, "#EXTINF:{secs},{}", one_line(&title))?;
        writeln!(out, "{}", one_line(loc))?;
    }
    out.flush()?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)] // tests
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes() {
        let src = "\u{feff}#EXTM3U\n#PLAYLIST:Mine\n#EXTINF:215,Ana - Song\nsub/a.mp3\n../evil.mp3\nfile:///C:/m/b%20c.mp3\nsub/a.mp3\nhttps://x/y\n";
        let snap = read(src.as_bytes(), Some("D:/Music")).unwrap();
        assert_eq!(snap.tracks.len(), 3);
        assert_eq!(snap.tracks[0].path.as_deref(), Some("D:/Music/sub/a.mp3"));
        assert_eq!(snap.tracks[0].artist.as_deref(), Some("Ana"));
        assert_eq!(snap.tracks[1].path.as_deref(), Some("C:/m/b c.mp3"));
        assert!(snap.tracks[2].stream_uri.is_some());
        let SnapNode::Playlist { name, entries } = &snap.playlists[0] else {
            panic!("playlist")
        };
        assert_eq!(name, "Mine");
        assert_eq!(entries, &["1", "2", "1", "3"]);
        let mut out = Vec::new();
        write(name, &snap.tracks, &mut out).unwrap();
        let again = read(out.as_slice(), None).unwrap();
        assert_eq!(again.tracks.len(), 3);
        assert!(read(&b"a.mp3\n"[..], None).unwrap().tracks.is_empty());
    }
}

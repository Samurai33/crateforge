//! Apple Music / iTunes `Library.xml` (SYNC-07): read.
//!
//! A property list; parsed with the `plist` crate after a size check. Hostile input: caps on
//! tracks, playlist entries and playlist depth, text truncated, no panics.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::time::UNIX_EPOCH;

use cf_core::snapshot::{DjApp, SnapNode, SnapTrack, Snapshot, limits};
use plist::{Dictionary, Value};
use quick_xml::Reader;
use quick_xml::events::Event;

use crate::error::{FormatError, Result};
use crate::rekordbox::location_to_path;
use cf_core::snapshot::limits::MAX_LISTS;

const NAME: &str = "Apple Music";

fn clip(s: &str) -> String {
    s.chars().take(limits::MAX_TEXT).collect()
}

fn text(d: &Dictionary, k: &str) -> Option<String> {
    d.get(k)
        .and_then(Value::as_string)
        .filter(|s| !s.is_empty())
        .map(clip)
}

fn int(d: &Dictionary, k: &str) -> Option<i64> {
    let v = d.get(k)?;
    v.as_signed_integer()
        .or_else(|| v.as_unsigned_integer().and_then(|u| i64::try_from(u).ok()))
}

fn int32(d: &Dictionary, k: &str) -> Option<i32> {
    int(d, k)
        .and_then(|v| i32::try_from(v).ok())
        .filter(|v| *v > 0)
}

fn flag(d: &Dictionary, k: &str) -> bool {
    d.get(k).and_then(Value::as_boolean).unwrap_or(false)
}

/// Key used for ids: integers as decimal, strings as-is.
fn id_string(v: &Value) -> Option<String> {
    v.as_signed_integer()
        .map(|i| i.to_string())
        .or_else(|| v.as_unsigned_integer().map(|u| u.to_string()))
        .or_else(|| v.as_string().map(clip))
}

fn track_from(d: &Dictionary, fallback_id: &str) -> SnapTrack {
    let mut t = SnapTrack {
        external_id: d
            .get("Track ID")
            .and_then(id_string)
            .unwrap_or_else(|| fallback_id.to_owned()),
        title: text(d, "Name"),
        artist: text(d, "Artist"),
        album: text(d, "Album"),
        album_artist: text(d, "Album Artist"),
        genre: text(d, "Genre"),
        composer: text(d, "Composer"),
        grouping: text(d, "Grouping"),
        comment: text(d, "Comments"),
        kind: text(d, "Kind"),
        year: int32(d, "Year"),
        track_no: int32(d, "Track Number"),
        disc_no: int32(d, "Disc Number"),
        bpm: int(d, "BPM").filter(|b| *b > 0).map(|b| b as f64),
        play_count: int(d, "Play Count"),
        bitrate: int32(d, "Bit Rate"),
        sample_rate: int32(d, "Sample Rate"),
        file_size: int(d, "Size").filter(|s| *s >= 0),
        duration_ms: int(d, "Total Time").filter(|s| *s >= 0).map(|s| s as f64),
        ..SnapTrack::default()
    };
    t.rating = int(d, "Rating").map(|r| {
        // 0..=100 in steps of 20 (half stars: 10); round to whole stars.
        let stars = ((r.clamp(0, 100) + 10) / 20).clamp(0, 5);
        u8::try_from(stars).unwrap_or(5)
    });
    t.date_added_ms = d.get("Date Added").and_then(Value::as_date).map(|date| {
        let st: std::time::SystemTime = date.into();
        match st.duration_since(UNIX_EPOCH) {
            Ok(dur) => i64::try_from(dur.as_millis()).unwrap_or(i64::MAX),
            Err(e) => i64::try_from(e.duration().as_millis()).map_or(i64::MIN, |m| -m),
        }
    });
    if let Some(loc) = d
        .get("Location")
        .and_then(Value::as_string)
        .filter(|l| !l.is_empty())
    {
        if loc
            .get(..5)
            .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
        {
            t.path = location_to_path(loc);
        } else if loc.contains("://") {
            t.stream_uri = Some(clip(loc));
        }
    }
    t
}

struct Item {
    pid: String,
    parent: Option<String>,
    node: ItemKind,
}

enum ItemKind {
    Folder(String),
    Playlist(String, Vec<String>),
}

fn build(
    idx: usize,
    items: &[Item],
    kids: &HashMap<usize, Vec<usize>>,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> Result<Option<SnapNode>> {
    if depth > limits::MAX_DEPTH {
        return Err(FormatError::TooDeep);
    }
    let Some(item) = items.get(idx) else {
        return Ok(None);
    };
    if !seen.insert(idx) {
        return Ok(None);
    }
    Ok(Some(match &item.node {
        ItemKind::Playlist(name, entries) => SnapNode::Playlist {
            name: name.clone(),
            entries: entries.clone(),
        },
        ItemKind::Folder(name) => {
            let mut children = Vec::new();
            for &c in kids.get(&idx).map_or(&[][..], Vec::as_slice) {
                if let Some(n) = build(c, items, kids, depth + 1, seen)? {
                    children.push(n);
                }
            }
            SnapNode::Folder {
                name: name.clone(),
                children,
            }
        }
    }))
}

/// XML plists only: no binary, no DOCTYPE internal subset (entities), bounded depth.
fn prescan(bytes: &[u8]) -> Result<()> {
    if bytes.starts_with(b"bplist") {
        return Err(FormatError::Invalid(NAME));
    }
    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut depth = 0_usize;
    loop {
        buf.clear();
        match reader
            .read_event_into(&mut buf)
            .map_err(|_| FormatError::Invalid(NAME))?
        {
            Event::DocType(t) => {
                let d: &[u8] = t.as_ref().as_bytes();
                if d.contains(&b'[') || d.windows(7).any(|w| w.eq_ignore_ascii_case(b"<!ENTIT")) {
                    return Err(FormatError::Doctype);
                }
            }
            Event::Start(_) => {
                depth += 1;
                if depth > limits::MAX_DEPTH {
                    return Err(FormatError::TooDeep);
                }
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Eof => return Ok(()),
            _ => {}
        }
    }
}

/// Reads an iTunes / Music `Library.xml` plist (XML only).
pub fn read(mut r: impl Read + Seek) -> Result<Snapshot> {
    let len = r.seek(SeekFrom::End(0))?;
    if len > limits::MAX_FILE_BYTES {
        return Err(FormatError::TooLarge);
    }
    r.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    r.take(limits::MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > limits::MAX_FILE_BYTES) {
        return Err(FormatError::TooLarge);
    }
    prescan(&bytes)?;
    let root = Value::from_reader(Cursor::new(bytes)).map_err(|_| FormatError::Invalid(NAME))?;
    let root = root.into_dictionary().ok_or(FormatError::Invalid(NAME))?;

    let mut snap = Snapshot {
        app: Some(DjApp::AppleMusic),
        version: root
            .get("Application Version")
            .and_then(Value::as_string)
            .map(clip),
        ..Snapshot::default()
    };

    let mut known = HashSet::new();
    if let Some(tracks) = root.get("Tracks").and_then(Value::as_dictionary) {
        if tracks.len() > limits::MAX_TRACKS {
            return Err(FormatError::TooMany);
        }
        for (key, v) in tracks {
            if let Some(d) = v.as_dictionary() {
                let t = track_from(d, key);
                known.insert(t.external_id.clone());
                snap.tracks.push(t);
            }
        }
    }

    let mut items: Vec<Item> = Vec::new();
    let mut entry_count = 0_usize;
    if let Some(lists) = root.get("Playlists").and_then(Value::as_array) {
        if lists.len() > MAX_LISTS {
            return Err(FormatError::TooMany);
        }
        for v in lists {
            let Some(d) = v.as_dictionary() else { continue };
            // The library itself and Apple's built-in lists (Music, Podcasts, ...) are not user data.
            if flag(d, "Master")
                || d.contains_key("Distinguished Kind")
                || d.get("Visible").and_then(Value::as_boolean) == Some(false)
            {
                continue;
            }
            let name = text(d, "Name").unwrap_or_default();
            let pid = text(d, "Playlist Persistent ID").unwrap_or_default();
            let parent = text(d, "Parent Persistent ID");
            let node = if flag(d, "Folder") {
                ItemKind::Folder(name)
            } else {
                let mut entries = Vec::new();
                for it in d
                    .get("Playlist Items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let id = it
                        .as_dictionary()
                        .and_then(|e| e.get("Track ID"))
                        .and_then(id_string);
                    if let Some(id) = id.filter(|id| known.contains(id)) {
                        entry_count += 1;
                        if entry_count > limits::MAX_PLAYLIST_ENTRIES {
                            return Err(FormatError::TooMany);
                        }
                        entries.push(id);
                    }
                }
                ItemKind::Playlist(name, entries)
            };
            items.push(Item { pid, parent, node });
        }
    }

    let by_pid: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| !i.pid.is_empty())
        .map(|(n, i)| (i.pid.as_str(), n))
        .collect();
    let mut kids: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut roots = Vec::new();
    for (n, it) in items.iter().enumerate() {
        match it.parent.as_deref().and_then(|p| by_pid.get(p)).copied() {
            Some(p) if p != n => kids.entry(p).or_default().push(n),
            _ => roots.push(n),
        }
    }
    let mut seen = HashSet::new();
    for r in roots {
        if let Some(n) = build(r, &items, &kids, 0, &mut seen)? {
            snap.playlists.push(n);
        }
    }
    Ok(snap)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;
    use std::io::Cursor;

    const FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Application Version</key><string>1.4.0</string>
<key>Tracks</key><dict>
 <key>100</key><dict><key>Track ID</key><integer>100</integer><key>Name</key><string>Song</string>
  <key>Artist</key><string>Ana</string><key>BPM</key><integer>124</integer><key>Rating</key><integer>80</integer>
  <key>Total Time</key><integer>215000</integer><key>Year</key><integer>2019</integer>
  <key>Date Added</key><date>2023-04-05T00:00:00Z</date>
  <key>Location</key><string>file://localhost/Users/me/Music/So%20ng.mp3</string></dict>
 <key>101</key><dict><key>Track ID</key><integer>101</integer><key>Name</key><string>Remote</string></dict>
</dict>
<key>Playlists</key><array>
 <dict><key>Name</key><string>Library</string><key>Master</key><true/><key>Playlist Persistent ID</key><string>M</string>
  <key>Playlist Items</key><array><dict><key>Track ID</key><integer>100</integer></dict></array></dict>
 <dict><key>Name</key><string>Music</string><key>Distinguished Kind</key><integer>4</integer><key>Playlist Persistent ID</key><string>D</string></dict>
 <dict><key>Name</key><string>Folder</string><key>Folder</key><true/><key>Playlist Persistent ID</key><string>F</string></dict>
 <dict><key>Name</key><string>Mine</string><key>Playlist Persistent ID</key><string>P</string><key>Parent Persistent ID</key><string>F</string>
  <key>Playlist Items</key><array><dict><key>Track ID</key><integer>100</integer></dict><dict><key>Track ID</key><integer>999</integer></dict></array></dict>
</array></dict></plist>"#;

    #[test]
    fn reads_fixture() {
        let s = read(Cursor::new(FIXTURE.as_bytes())).unwrap();
        assert_eq!(s.app, Some(DjApp::AppleMusic));
        assert_eq!(s.tracks.len(), 2);
        let t = &s.tracks[0];
        assert_eq!(t.external_id, "100");
        assert_eq!(t.path.as_deref(), Some("/Users/me/Music/So ng.mp3"));
        assert_eq!(t.rating, Some(4));
        assert_eq!(t.bpm, Some(124.0));
        assert_eq!(t.date_added_ms, Some(1_680_652_800_000));
        assert!(s.tracks[1].path.is_none());
        assert_eq!(
            s.playlists,
            vec![SnapNode::Folder {
                name: "Folder".into(),
                children: vec![SnapNode::Playlist {
                    name: "Mine".into(),
                    entries: vec!["100".into()]
                }],
            }]
        );
    }

    #[test]
    fn rejects_entity_deep_and_binary() {
        let ent =
            "<?xml version=\"1.0\"?><!DOCTYPE plist [<!ENTITY a \"b\">]><plist><dict/></plist>";
        assert!(matches!(
            read(Cursor::new(ent.as_bytes())),
            Err(FormatError::Doctype)
        ));
        let deep = format!(
            "<plist>{}{}</plist>",
            "<array>".repeat(70),
            "</array>".repeat(70)
        );
        assert!(matches!(
            read(Cursor::new(deep.as_bytes())),
            Err(FormatError::TooDeep)
        ));
        assert!(matches!(
            read(Cursor::new(&b"bplist00xx"[..])),
            Err(FormatError::Invalid(_))
        ));
    }

    #[test]
    fn rejects_garbage() {
        assert!(matches!(
            read(Cursor::new(&b"nope"[..])),
            Err(FormatError::Invalid(_))
        ));
    }
}

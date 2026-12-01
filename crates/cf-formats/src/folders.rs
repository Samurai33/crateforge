//! A music folder as playlists (SYNC-21): one playlist per folder that holds audio files, nested
//! folders mirrored as playlist folders. Pure: the caller walks the disk (`cf_scan::walk`) and
//! passes the files it found; nothing here touches the filesystem.

use std::collections::BTreeMap;

use cf_core::snapshot::{SnapNode, SnapTrack, Snapshot, limits};

use crate::error::{FormatError, Result};

#[derive(Default)]
struct Dir {
    files: Vec<String>,
    children: BTreeMap<String, Dir>,
}

/// Builds the playlist tree for `root` (forward slashes, no trailing slash) from `files` (the full
/// paths under it, same form). A folder with both files and subfolders becomes a playlist folder
/// whose first child is a playlist of its own files, named like the folder. The root's own files
/// form a playlist named `root_name`. Files outside `root` are ignored. Entries are sorted by path.
pub fn tree(root: &str, root_name: &str, files: &[String]) -> Result<Snapshot> {
    if files.len() > limits::MAX_TRACKS {
        return Err(FormatError::TooMany);
    }
    let prefix = format!("{}/", root.trim_end_matches('/'));
    let mut top = Dir::default();
    let mut sorted: Vec<&String> = files.iter().collect();
    sorted.sort_unstable_by_key(|f| f.to_lowercase());
    sorted.dedup();
    let mut tracks = Vec::with_capacity(sorted.len());
    for path in sorted {
        let Some(rel) = path.strip_prefix(&prefix) else {
            continue;
        };
        let mut parts: Vec<&str> = rel.split('/').collect();
        parts.pop(); // the file name
        if parts.len() > limits::MAX_DEPTH {
            return Err(FormatError::TooDeep);
        }
        let mut dir = &mut top;
        for part in parts {
            dir = dir.children.entry(part.to_owned()).or_default();
        }
        dir.files.push(path.clone());
        tracks.push(SnapTrack {
            external_id: path.clone(),
            path: Some(path.clone()),
            ..SnapTrack::default()
        });
    }
    let mut count = 0_usize;
    let mut playlists = Vec::new();
    if !top.files.is_empty() {
        count += 1;
        playlists.push(SnapNode::Playlist {
            name: root_name.to_owned(),
            entries: std::mem::take(&mut top.files),
        });
    }
    for (name, dir) in top.children {
        playlists.push(node(name, dir, &mut count)?);
    }
    Ok(Snapshot {
        tracks,
        playlists,
        ..Snapshot::default()
    })
}

fn node(name: String, dir: Dir, count: &mut usize) -> Result<SnapNode> {
    *count += 1;
    if *count > limits::MAX_LISTS {
        return Err(FormatError::TooMany);
    }
    if dir.children.is_empty() {
        return Ok(SnapNode::Playlist {
            name,
            entries: dir.files,
        });
    }
    let mut children = Vec::with_capacity(dir.children.len() + 1);
    if !dir.files.is_empty() {
        *count += 1;
        children.push(SnapNode::Playlist {
            name: name.clone(),
            entries: dir.files,
        });
    }
    for (child_name, child) in dir.children {
        children.push(node(child_name, child, count)?);
    }
    Ok(SnapNode::Folder { name, children })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn mirrors_the_tree() {
        let files: Vec<String> = [
            "C:/Music/top.mp3",
            "C:/Music/House/b.mp3",
            "C:/Music/House/a.mp3",
            "C:/Music/House/Deep/c.flac",
            "C:/Music/Techno/d.mp3",
            "D:/Elsewhere/x.mp3",
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let snap = tree("C:/Music", "Music", &files).unwrap();
        assert_eq!(snap.tracks.len(), 5);
        let pl = |name: &str, entries: &[&str]| SnapNode::Playlist {
            name: name.into(),
            entries: entries.iter().map(|e| (*e).to_owned()).collect(),
        };
        assert_eq!(
            snap.playlists,
            [
                pl("Music", &["C:/Music/top.mp3"]),
                SnapNode::Folder {
                    name: "House".into(),
                    children: vec![
                        pl("House", &["C:/Music/House/a.mp3", "C:/Music/House/b.mp3"]),
                        pl("Deep", &["C:/Music/House/Deep/c.flac"]),
                    ],
                },
                pl("Techno", &["C:/Music/Techno/d.mp3"]),
            ]
        );
    }
}

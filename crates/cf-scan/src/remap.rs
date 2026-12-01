//! Drive remap (LIB-14): `E:/Music` → `/Volumes/DJ_SSD/Music`, applied when a stored path is
//! opened, so one library keeps working when a drive gets another letter or mount point. Stored
//! paths never change; the remapped result still has to pass `fs_guard` like any other path.

use std::borrow::Cow;

use unicode_normalization::UnicodeNormalization;

/// Longest prefix we accept in a rule (a path, not a document).
const MAX_RULE_LEN: usize = 1024;

/// One rule. Both sides are in stored-path form: NFC, `/` separators, no trailing `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemapRule {
    pub from: String,
    pub to: String,
}

/// Brings a user-supplied or OS path to stored-path form; `None` if it's empty, relative-looking
/// or too long.
pub fn normalize(prefix: &str) -> Option<String> {
    let s: String = prefix.trim().nfc().collect::<String>().replace('\\', "/");
    let s = s.trim_end_matches('/');
    let absolute = s.starts_with('/') || s.as_bytes().get(1) == Some(&b':');
    if s.is_empty()
        || s.len() > MAX_RULE_LEN
        || !absolute
        || s.contains("/../")
        || s.ends_with("/..")
    {
        return None;
    }
    Some(s.to_owned())
}

/// The path to open for a stored path: the longest matching rule wins; no match → unchanged.
/// Prefixes match whole components, ignoring ASCII case (drive letters, Windows folders).
pub fn apply<'a>(rules: &[RemapRule], path: &'a str) -> Cow<'a, str> {
    let best = rules
        .iter()
        .filter(|r| {
            path.len() >= r.from.len()
                && path.as_bytes()[..r.from.len()].eq_ignore_ascii_case(r.from.as_bytes())
                && matches!(path.as_bytes().get(r.from.len()), None | Some(b'/'))
        })
        .max_by_key(|r| r.from.len());
    match best {
        Some(r) => Cow::Owned(format!("{}{}", r.to, &path[r.from.len()..])),
        None => Cow::Borrowed(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(from: &str, to: &str) -> RemapRule {
        RemapRule {
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn remaps_whole_components_longest_first() {
        let rules = [
            rule("E:/Music", "/Volumes/SSD/Music"),
            rule("E:/Music/Old", "/Volumes/Archive"),
        ];
        assert_eq!(apply(&rules, "e:/music/a.mp3"), "/Volumes/SSD/Music/a.mp3");
        assert_eq!(
            apply(&rules, "E:/Music/Old/b.mp3"),
            "/Volumes/Archive/b.mp3"
        );
        assert_eq!(apply(&rules, "E:/Musical/c.mp3"), "E:/Musical/c.mp3");
        assert_eq!(apply(&rules, "D:/x.mp3"), "D:/x.mp3");
    }

    #[test]
    fn normalizes_rule_paths() {
        assert_eq!(normalize("E:\\Music\\").as_deref(), Some("E:/Music"));
        assert_eq!(normalize("/Volumes/SSD/").as_deref(), Some("/Volumes/SSD"));
        assert_eq!(normalize("Music"), None);
        assert_eq!(normalize("/a/../b"), None);
        assert_eq!(normalize("  "), None);
    }
}

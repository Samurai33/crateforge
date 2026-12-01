//! Path policy for every filesystem operation (SECURITY.md §1 "Filesystem").
//!
//! Paths reach us from hostile places: DJ databases, playlists, XML/NML files, rename templates.
//! Every file operation in CrateForge takes a [`GuardedPath`], which only [`PathPolicy::check`]
//! and [`PathPolicy::check_new`] can produce. The order of checks matters:
//!
//! 1. **Lexical rules, no filesystem access**: reject empty paths, NUL, relative paths, `..`,
//!    Windows-invalid characters (incl. `:` → no NTFS alternate data streams) and reserved device
//!    names in any component, on every OS.
//! 2. **Lexical containment, no filesystem access**: the path must already lie under an approved
//!    root (as given or canonical). A hostile `\\attacker\share\x.mp3` or `/net/host/…` is refused
//!    here, *before* `canonicalize` could open it (which would make Windows send NTLM credentials
//!    to the attacker, or trigger an automount). Every failure outside the roots is reported as
//!    [`PathError::OutsideRoots`], so errors reveal nothing about the rest of the disk.
//! 3. **Canonical containment**: resolve symlinks and re-check, so a symlink inside a root that
//!    points outside it is refused.
//!
//! Remaining gap (time-of-check/time-of-use): a [`GuardedPath`] is a checked path, not an open
//! handle. File operations must open targets with `create_new(true)` (`O_EXCL`, does not follow a
//! final symlink) and re-check right before destructive operations.

use std::{
    ffi::OsStr,
    fmt,
    path::{Component, Path, PathBuf, Prefix},
};

/// Longest path we accept (bytes). Real music paths are far shorter; Windows long paths ≈ 32k.
const MAX_PATH_LEN: usize = 4096;

/// Windows device names, reserved in every directory regardless of extension (`nul.txt` too).
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
    "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT0", "LPT1", "LPT2", "LPT3",
    "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];

/// Characters Windows forbids in a file name (plus ASCII control characters, checked separately).
const INVALID_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*', '\\'];

/// Why a path was refused. Messages never include the path (SECURITY.md §4).
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PathError {
    #[error("path is empty")]
    Empty,
    #[error("path is too long")]
    TooLong,
    #[error("path contains a NUL byte")]
    Nul,
    #[error("path must be absolute")]
    NotAbsolute,
    #[error("path contains a '..' component")]
    ParentTraversal,
    #[error("path contains a reserved or invalid name")]
    ReservedName,
    #[error("path is not inside an approved library folder")]
    OutsideRoots,
    #[error("path has no parent folder")]
    NoParent,
    #[error("a file or link already exists at the target")]
    TargetExists,
    #[error("a whole drive or filesystem root cannot be approved")]
    RootTooBroad,
    #[error("path could not be resolved: {0}")]
    Unresolvable(std::io::ErrorKind),
}

/// A path that passed the policy: absolute, canonical, inside an approved root.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct GuardedPath {
    path: PathBuf,
    is_root: bool,
}

impl GuardedPath {
    pub fn as_path(&self) -> &Path {
        &self.path
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.path
    }

    /// True if this *is* an approved root. Destructive operations (delete, move) must refuse it.
    pub fn is_root(&self) -> bool {
        self.is_root
    }
}

impl AsRef<Path> for GuardedPath {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

// Debug prints only the file name: paths are user data and end up in logs.
impl fmt::Debug for GuardedPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.path.file_name().map(OsStr::to_string_lossy);
        f.debug_tuple("GuardedPath").field(&name).finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Root {
    /// As the user chose it (lexically checked) — for the pre-filesystem containment test.
    given: PathBuf,
    /// Symlinks resolved — for the final containment test.
    canonical: PathBuf,
    /// `canonical` without Windows' verbatim prefix — the form stored paths use (`walk::path_key`),
    /// e.g. a mapped drive `Z:\Music` resolves to `\\?\UNC\srv\share\Music` → `\\srv\share\Music`.
    /// Lexical test only; the canonical test below still decides.
    plain: PathBuf,
}

/// The folders the user approved (music folders, DJ app library folders, backup folder).
#[derive(Debug, Default, Clone)]
pub struct PathPolicy {
    roots: Vec<Root>,
}

impl PathPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// Approves a folder chosen by the user in a native picker. It must exist, and it may not be a
    /// whole drive or filesystem root.
    pub fn add_root(&mut self, root: impl AsRef<Path>) -> Result<(), PathError> {
        let given = root.as_ref();
        lexical_check(given)?;
        if given.parent().is_none() {
            return Err(PathError::RootTooBroad);
        }
        let canonical = given
            .canonicalize()
            .map_err(|e| PathError::Unresolvable(e.kind()))?;
        if canonical.parent().is_none() {
            return Err(PathError::RootTooBroad);
        }
        let plain = canonical.to_str().map_or_else(
            || canonical.clone(),
            |s| PathBuf::from(crate::walk::strip_verbatim(s).as_ref()),
        );
        let root = Root {
            given: given.to_path_buf(),
            canonical,
            plain,
        };
        if !self.roots.contains(&root) {
            self.roots.push(root);
        }
        Ok(())
    }

    /// Adds roots another policy already validated (no filesystem access, so it's safe to call
    /// while holding a lock).
    pub fn merge(&mut self, other: &Self) {
        for root in &other.roots {
            if !self.roots.contains(root) {
                self.roots.push(root.clone());
            }
        }
    }

    /// Canonical approved roots.
    pub fn roots(&self) -> impl Iterator<Item = &Path> {
        self.roots.iter().map(|r| r.canonical.as_path())
    }

    /// Whether `path` passes the lexical rules and sits under an approved root, without touching
    /// the filesystem (steps 1–2 of [`Self::check`]). A hint for the UI ("these tracks are in
    /// folders you haven't approved"), never a substitute for `check` before opening a file.
    pub fn contains_lexically(&self, path: impl AsRef<Path>) -> bool {
        self.pre_check(path.as_ref()).is_ok()
    }

    /// Validates an existing file or folder.
    pub fn check(&self, path: impl AsRef<Path>) -> Result<GuardedPath, PathError> {
        let path = path.as_ref();
        self.pre_check(path)?;
        let canonical = path
            .canonicalize()
            .map_err(|e| PathError::Unresolvable(e.kind()))?;
        self.inside_canonical_roots(canonical)
    }

    /// Validates the target of a create/move/copy/rename. The parent must exist inside a root and
    /// **nothing may exist at the target** (not a file, not a dangling symlink): callers pick
    /// another name on [`PathError::TargetExists`] and open with `create_new(true)`.
    pub fn check_new(&self, path: impl AsRef<Path>) -> Result<GuardedPath, PathError> {
        let path = path.as_ref();
        self.pre_check(path)?;
        let name = path.file_name().ok_or(PathError::NoParent)?;
        let parent = path.parent().ok_or(PathError::NoParent)?;
        let parent = parent
            .canonicalize()
            .map_err(|e| PathError::Unresolvable(e.kind()))?;
        let target = parent.join(name);
        match std::fs::symlink_metadata(&target) {
            Ok(_) => return Err(PathError::TargetExists),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(PathError::Unresolvable(e.kind())),
        }
        self.inside_canonical_roots(target)
    }

    /// Steps 1 and 2: everything that can be decided without touching the filesystem.
    fn pre_check(&self, path: &Path) -> Result<(), PathError> {
        lexical_check(path)?;
        let inside = self.roots.iter().any(|r| {
            path.starts_with(&r.given)
                || path.starts_with(&r.canonical)
                || path.starts_with(&r.plain)
        });
        if inside {
            Ok(())
        } else {
            Err(PathError::OutsideRoots)
        }
    }

    fn inside_canonical_roots(&self, canonical: PathBuf) -> Result<GuardedPath, PathError> {
        let root = self
            .roots
            .iter()
            .find(|r| canonical.starts_with(&r.canonical));
        match root {
            Some(r) => Ok(GuardedPath {
                is_root: canonical == r.canonical,
                path: canonical,
            }),
            None => Err(PathError::OutsideRoots),
        }
    }
}

/// Checks that need no filesystem access. Public so importers can reject hostile paths from a DJ
/// database early, before the file even needs to exist.
pub fn lexical_check(path: &Path) -> Result<(), PathError> {
    let raw = path.as_os_str();
    if raw.is_empty() {
        return Err(PathError::Empty);
    }
    if raw.len() > MAX_PATH_LEN {
        return Err(PathError::TooLong);
    }
    if raw.as_encoded_bytes().contains(&0) {
        return Err(PathError::Nul);
    }
    if !path.is_absolute() {
        return Err(PathError::NotAbsolute);
    }
    for component in path.components() {
        match component {
            Component::ParentDir => return Err(PathError::ParentTraversal),
            // Device namespace (`\\.\COM1`) is never a library location.
            Component::Prefix(p) if matches!(p.kind(), Prefix::DeviceNS(_)) => {
                return Err(PathError::ReservedName);
            }
            Component::Normal(name) if !is_portable_name(name) => {
                return Err(PathError::ReservedName);
            }
            _ => {}
        }
    }
    Ok(())
}

fn is_portable_name(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    if name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    if name
        .chars()
        .any(|c| c.is_ascii_control() || INVALID_CHARS.contains(&c))
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    !RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cf-guard-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("music/sub")).unwrap();
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        std::fs::write(dir.join("music/sub/a.mp3"), b"x").unwrap();
        std::fs::write(dir.join("outside/b.mp3"), b"x").unwrap();
        dir
    }

    #[test]
    fn lexical_rules() {
        let abs = std::env::temp_dir();
        assert_eq!(lexical_check(Path::new("")), Err(PathError::Empty));
        assert_eq!(
            lexical_check(Path::new("rel/a.mp3")),
            Err(PathError::NotAbsolute)
        );
        assert_eq!(
            lexical_check(&abs.join("a/../b")),
            Err(PathError::ParentTraversal)
        );
        for bad in [
            "CON",
            "nul.txt",
            "Com1 .mp3",
            "track.",
            "CONOUT$",
            "LPT¹.wav",
            // Not "a:stream": Windows parses a one-letter "a:" as a drive, so join() would replace
            // the whole path instead of testing an alternate data stream name.
            "track.mp3:stream",
            "x?.mp3",
            "t\u{1}.mp3",
        ] {
            assert_eq!(
                lexical_check(&abs.join(bad)),
                Err(PathError::ReservedName),
                "{bad}"
            );
        }
        assert!(lexical_check(&abs.join("Console - Live (Remix).mp3")).is_ok());
    }

    #[test]
    fn outside_paths_are_refused_without_touching_the_filesystem() {
        let dir = tmp("pre");
        let mut policy = PathPolicy::new();
        policy.add_root(dir.join("music")).unwrap();
        // Does not exist, and would hang/leak if opened: must fail lexically, as OutsideRoots.
        // Windows: a UNC path would send NTLM credentials to the host if it were ever opened.
        let hostile: &[&str] = if cfg!(windows) {
            &[
                r"\\attacker\share\x.mp3",
                r"\\?\UNC\attacker\share\x.mp3",
                r"Z:\nonexistent\x.mp3",
            ]
        } else {
            &["/net/attacker/share/x.mp3", "/nonexistent/x.mp3"]
        };
        for &hostile in hostile {
            assert_eq!(
                policy.check(hostile),
                Err(PathError::OutsideRoots),
                "{hostile}"
            );
            assert_eq!(
                policy.check_new(hostile),
                Err(PathError::OutsideRoots),
                "{hostile}"
            );
        }
        assert_eq!(
            policy.check(dir.join("outside/b.mp3")),
            Err(PathError::OutsideRoots)
        );
    }

    #[test]
    fn roots_and_targets() {
        let dir = tmp("roots");
        let mut policy = PathPolicy::new();
        let fs_root = if cfg!(windows) { r"C:\" } else { "/" };
        assert_eq!(policy.add_root(fs_root), Err(PathError::RootTooBroad));
        policy.add_root(dir.join("music")).unwrap();
        let file = policy.check(dir.join("music/sub/a.mp3")).unwrap();
        assert!(!file.is_root());
        assert!(policy.check(dir.join("music")).unwrap().is_root());
        assert!(policy.check_new(dir.join("music/sub/new.mp3")).is_ok());
        assert_eq!(
            policy.check_new(dir.join("music/sub/a.mp3")),
            Err(PathError::TargetExists)
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.join("outside"), dir.join("music/escape")).unwrap();
            assert_eq!(
                policy.check(dir.join("music/escape/b.mp3")),
                Err(PathError::OutsideRoots)
            );
            std::os::unix::fs::symlink(dir.join("outside/b.mp3"), dir.join("music/link.mp3"))
                .unwrap();
            assert_eq!(
                policy.check_new(dir.join("music/link.mp3")),
                Err(PathError::TargetExists),
                "an existing symlink at the target must not be written through"
            );
        }
    }
}

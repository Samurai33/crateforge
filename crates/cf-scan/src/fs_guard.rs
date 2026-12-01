//! Path policy for every filesystem operation (SECURITY.md §1 "Filesystem").
//!
//! Paths reach us from hostile places: DJ databases, playlists, XML/NML files, rename templates.
//! Every file operation in CrateForge takes a [`GuardedPath`], which can only be produced by
//! [`PathPolicy::check`] or [`PathPolicy::check_new`]. The policy:
//!
//! 1. rejects empty paths, NUL bytes, relative paths and `..` components *before* touching the
//!    filesystem (no traversal tricks, no dependence on the current directory);
//! 2. rejects Windows reserved device names (`CON`, `NUL`, `COM1`, …) and trailing dots/spaces in
//!    any component, on every OS, so a library stays portable;
//! 3. canonicalizes (resolving symlinks) and requires the result to be inside a user-approved root.
//!
//! Roots are themselves canonicalized when added, so a symlinked root works and a symlink *inside*
//! a root that points outside it is refused.

use std::{
    ffi::OsStr,
    fmt,
    path::{Component, Path, PathBuf},
};

/// Longest path we accept (bytes of the UTF-8/OS representation). Generous: real music paths are
/// far shorter, and Windows long-path mode allows ~32k.
const MAX_PATH_LEN: usize = 4096;

/// Windows device names, reserved in every directory regardless of extension (`nul.txt` too).
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Why a path was refused. Messages never include the full path (SECURITY.md §4); callers that
/// need it for diagnostics keep the original input themselves.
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
    #[error("path could not be resolved: {0}")]
    Unresolvable(std::io::ErrorKind),
}

/// A path that passed the policy: absolute, canonical, inside an approved root.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct GuardedPath(PathBuf);

impl GuardedPath {
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub fn into_path_buf(self) -> PathBuf {
        self.0
    }
}

impl AsRef<Path> for GuardedPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

// Debug deliberately prints only the file name: paths are user data and end up in logs.
impl fmt::Debug for GuardedPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.0.file_name().map(OsStr::to_string_lossy);
        f.debug_tuple("GuardedPath").field(&name).finish()
    }
}

/// The set of folders the user approved (music folders, DJ app library folders, backup folder).
#[derive(Debug, Default, Clone)]
pub struct PathPolicy {
    roots: Vec<PathBuf>,
}

impl PathPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an approved root. It must exist; it is stored canonicalized.
    pub fn add_root(&mut self, root: impl AsRef<Path>) -> Result<(), PathError> {
        let root = root.as_ref();
        lexical_check(root)?;
        let canonical = root
            .canonicalize()
            .map_err(|e| PathError::Unresolvable(e.kind()))?;
        if !self.roots.iter().any(|r| r == &canonical) {
            self.roots.push(canonical);
        }
        Ok(())
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Validates an existing file or folder.
    pub fn check(&self, path: impl AsRef<Path>) -> Result<GuardedPath, PathError> {
        let path = path.as_ref();
        lexical_check(path)?;
        let canonical = path
            .canonicalize()
            .map_err(|e| PathError::Unresolvable(e.kind()))?;
        self.inside_roots(canonical)
    }

    /// Validates a path that is about to be created (move/copy/rename target, backup file):
    /// its parent must exist and be inside a root; the final name is checked lexically.
    pub fn check_new(&self, path: impl AsRef<Path>) -> Result<GuardedPath, PathError> {
        let path = path.as_ref();
        lexical_check(path)?;
        let name = path.file_name().ok_or(PathError::NoParent)?;
        let parent = path.parent().ok_or(PathError::NoParent)?;
        let parent = parent
            .canonicalize()
            .map_err(|e| PathError::Unresolvable(e.kind()))?;
        self.inside_roots(parent.join(name))
    }

    fn inside_roots(&self, canonical: PathBuf) -> Result<GuardedPath, PathError> {
        if self.roots.iter().any(|root| canonical.starts_with(root)) {
            Ok(GuardedPath(canonical))
        } else {
            Err(PathError::OutsideRoots)
        }
    }
}

/// Checks that need no filesystem access. Public so importers can reject hostile paths from a
/// DJ database early, before the file even needs to exist.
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
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    !RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cf-guard-{}", std::process::id()));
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
        assert_eq!(
            lexical_check(&abs.join("CON")),
            Err(PathError::ReservedName)
        );
        assert_eq!(
            lexical_check(&abs.join("nul.txt")),
            Err(PathError::ReservedName)
        );
        assert_eq!(
            lexical_check(&abs.join("Com1 .mp3")),
            Err(PathError::ReservedName)
        );
        assert_eq!(
            lexical_check(&abs.join("track.")),
            Err(PathError::ReservedName)
        );
        assert!(lexical_check(&abs.join("Console - Live.mp3")).is_ok());
    }

    #[test]
    fn roots_are_enforced() {
        let dir = tmp();
        let mut policy = PathPolicy::new();
        policy.add_root(dir.join("music")).unwrap();
        assert!(policy.check(dir.join("music/sub/a.mp3")).is_ok());
        assert_eq!(
            policy.check(dir.join("outside/b.mp3")),
            Err(PathError::OutsideRoots)
        );
        assert!(policy.check_new(dir.join("music/sub/new.mp3")).is_ok());
        assert_eq!(
            policy.check_new(dir.join("outside/new.mp3")),
            Err(PathError::OutsideRoots)
        );
        #[cfg(unix)]
        {
            let link = dir.join("music/escape");
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(dir.join("outside"), &link).unwrap();
            assert_eq!(
                policy.check(link.join("b.mp3")),
                Err(PathError::OutsideRoots),
                "symlink escaping a root must be refused"
            );
        }
    }
}

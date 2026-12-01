//! The app's cache folder (waveforms, album-art thumbnails). Every read and write goes through a
//! `fs_guard` policy rooted at the cache folder (SECURITY.md §2); file names are built from our
//! own ids and hashes, never from user input.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use cf_scan::PathPolicy;

/// Largest cache file we read back (thumbnails ≤ 20 MiB like the art protocol; waveforms are tiny).
const MAX_READ: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone)]
pub(crate) struct Cache {
    dir: PathBuf,
    policy: PathPolicy,
}

impl Cache {
    /// Creates `<dir>/{waveforms,art}` and approves `dir` as the only root.
    pub(crate) fn new(dir: PathBuf) -> anyhow::Result<Self> {
        for sub in ["waveforms", "art"] {
            std::fs::create_dir_all(dir.join(sub)).context("creating cache folders")?;
        }
        let mut policy = PathPolicy::new();
        policy.add_root(&dir).context("approving cache folder")?;
        Ok(Self { dir, policy })
    }

    pub(crate) fn path(&self, sub: &str, name: &str) -> PathBuf {
        self.dir.join(sub).join(name)
    }

    /// `None` when absent, unreadable or oversized.
    pub(crate) fn read(&self, path: &Path) -> Option<Vec<u8>> {
        let guarded = self.policy.check(path).ok()?;
        let meta = std::fs::metadata(guarded.as_path()).ok()?;
        if !meta.is_file() || meta.len() > MAX_READ {
            return None;
        }
        std::fs::read(guarded.as_path()).ok()
    }

    /// Writes `bytes` atomically: a fresh temp file, then rename over any stale entry.
    pub(crate) fn write(&self, path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
        use std::io::Write as _;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("cache name")?;
        let tmp_path = path.with_file_name(format!(
            ".{name}.{}-{}.tmp",
            std::process::id(),
            cf_core::time::now_ms()
        ));
        let tmp = self
            .policy
            .check_new(&tmp_path)
            .context("cache temp path")?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(tmp.as_path())
            .context("creating cache file")?;
        file.write_all(bytes).context("writing cache file")?;
        drop(file);
        // Target: either new (check_new) or a stale entry we replace (check).
        let target = self
            .policy
            .check_new(path)
            .or_else(|_| self.policy.check(path))
            .context("cache path")?;
        if let Err(e) = std::fs::rename(tmp.as_path(), target.as_path()) {
            let _ = std::fs::remove_file(tmp.as_path());
            return Err(e).context("renaming cache file");
        }
        Ok(())
    }
}

/// Album-art thumbnails: `art/<sha256>.jpg`, the only names `cfart://` serves (`art_protocol.rs`).
impl cf_scan::import::ArtStore for Cache {
    fn contains(&self, sha: &str) -> bool {
        self.policy
            .check(self.path("art", &format!("{sha}.jpg")))
            .is_ok()
    }

    fn put(&self, sha: &str, jpeg: &[u8]) -> bool {
        match self.write(&self.path("art", &format!("{sha}.jpg")), jpeg) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, "failed to cache album art");
                false
            }
        }
    }
}

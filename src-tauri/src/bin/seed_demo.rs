//! Fills the local library with synthetic tracks so the UI can be tried before import exists.
//! Usage: `pnpm seed:demo [count] [--force]` (default 10000). Dev tool (feature `dev-tools`).
//!
//! Safety: it writes to the app's real `library.db`, so it (1) refuses if the library already
//! holds non-demo tracks unless `--force`, (2) snapshots the db to `library.db.pre-seed.bak`
//! first, and (3) marks every row with `extra = {"demo":true}` so demo data can be deleted later.
#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::{Context as _, bail};
use cf_db::{Db, rusqlite::params};

const IDENTIFIER: &str = "dev.crateforge.desktop";
const WORDS: &[&str] = &[
    "deep", "night", "drive", "acid", "groove", "shadow", "sun", "echo", "pulse", "velvet", "neon",
    "storm", "silk", "rush", "orbit", "tribe", "mirage", "cobalt", "ember", "vortex", "saudade",
    "maré", "luz", "café",
];
const GENRES: &[&str] = &[
    "House",
    "Tech House",
    "Techno",
    "Deep House",
    "Melodic Techno",
    "Drum & Bass",
    "Afro House",
];
const FORMATS: &[(&str, i64)] = &[("MP3", 320), ("FLAC", 1411), ("AIFF", 1411), ("M4A", 256)];

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let force = args.iter().any(|a| a == "--force");
    let count: u32 = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map_or(Ok(10_000), |s| s.parse())
        .context("count")?;
    if count == 0 || count > 1_000_000 {
        bail!("count must be between 1 and 1000000");
    }
    let dir = data_dir()?.join(IDENTIFIER);
    std::fs::create_dir_all(&dir)?;
    let db_path = dir.join("library.db");
    let db = Db::open(&db_path)?;
    let real: i64 = db.read(|c| {
        Ok(c.query_row(
            "SELECT count(*) FROM track
             WHERE extra IS NULL OR json_extract(extra, '$.demo') IS NOT 1",
            [],
            |r| r.get(0),
        )?)
    })?;
    if real > 0 && !force {
        bail!("the library already has {real} real tracks; refusing to mix in demo data (--force)");
    }
    let backup = db_path.with_extension("db.pre-seed.bak");
    let _ = std::fs::remove_file(&backup);
    db.backup_to(&backup)
        .context("backing up the library before seeding")?;
    let now = cf_core::time::now_ms();
    let mut seed: u64 = 0x5eed_cafe;
    let mut rnd = move || {
        // xorshift64*: deterministic, good enough for demo data
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        seed.wrapping_mul(0x2545_f491_4f6c_dd1d)
    };
    let mut pick = |n: usize| usize::try_from(rnd() % n as u64).unwrap_or(0);
    let inserted = db.write(|tx| {
        let mut inserted = 0usize;
        let mut stmt = tx.prepare(
            "INSERT INTO track (path, path_lc, title, artist, album, genre, label, bpm, key_camelot,
               duration_ms, bitrate, year, rating, format, date_added, date_modified, extra)
             VALUES (?1, lower(?1), ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14,
                     '{\"demo\":true}')
             ON CONFLICT(path) DO NOTHING",
        )?;
        for i in 0..count {
            let w = |p: &mut dyn FnMut(usize) -> usize| WORDS[p(WORDS.len())];
            let title = format!("{} {}", cap(w(&mut pick)), w(&mut pick));
            let artist = format!("{} {}", cap(w(&mut pick)), cap(w(&mut pick)));
            let (format, bitrate) = FORMATS[pick(FORMATS.len())];
            let bpm = 110.0 + f64::from(u32::try_from(pick(4000)).unwrap_or(0)) / 100.0;
            let key = format!("{}{}", 1 + pick(12), if pick(2) == 0 { 'A' } else { 'B' });
            let path = format!("/demo/{artist}/{title} {i}.{}", format.to_lowercase());
            inserted += stmt.execute(params![
                path,
                title,
                artist,
                format!("{} EP", cap(w(&mut pick))),
                GENRES[pick(GENRES.len())],
                format!("{} Records", cap(w(&mut pick))),
                bpm,
                key,
                i64::try_from(180_000 + pick(360_000)).unwrap_or(0),
                bitrate,
                i64::try_from(1995 + pick(31)).unwrap_or(2000),
                i64::try_from(pick(6)).unwrap_or(0),
                format,
                now - i64::from(i) * 60_000,
            ])?;
        }
        Ok(inserted)
    })?;
    eprintln!(
        "inserted {inserted} of {count} demo tracks into {} (existing paths skipped)",
        dir.display()
    );
    Ok(())
}

fn cap(word: &str) -> String {
    let mut c = word.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// Same location Tauri's `app_data_dir()` resolves to.
fn data_dir() -> anyhow::Result<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("HOME not set")
    };
    if cfg!(target_os = "macos") {
        Ok(home()?.join("Library/Application Support"))
    } else if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .context("APPDATA not set")
    } else {
        // Like Tauri, ignore a relative XDG_DATA_HOME.
        match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
            Some(p) if p.is_absolute() => Ok(p),
            _ => Ok(home()?.join(".local/share")),
        }
    }
}

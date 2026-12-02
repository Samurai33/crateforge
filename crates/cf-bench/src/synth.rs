//! Synthetic library: Zipf-ish vocabulary, duplicates sprinkled in, playlists, tiny WAV files.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use cf_db::{Db, rusqlite::params};
use rayon::prelude::*;

use crate::Res;

pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    /// Skewed index in `0..n`: small indexes (common words) are much likelier.
    pub(crate) fn zipf(&mut self, n: u64) -> u64 {
        let u = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        ((u * u * u) * n as f64) as u64 % n
    }
}

const SYL: &[&str] = &[
    "ba", "be", "bi", "bo", "bu", "da", "de", "di", "do", "du", "fa", "fe", "fi", "fo", "ga", "ge",
    "gi", "go", "ka", "ke", "ki", "ko", "la", "le", "li", "lo", "lu", "ma", "me", "mi", "mo", "mu",
    "na", "ne", "ni", "no", "pa", "pe", "pi", "po", "ra", "re", "ri", "ro", "ru", "sa", "se", "si",
    "so", "su", "ta", "te", "ti", "to", "tu", "va", "ve", "vi", "za", "zo",
];
pub(crate) const VOCAB: u64 = 20_000;

/// Deterministic word number `i` (2 or 3 syllables), capitalized.
pub(crate) fn word(i: u64) -> String {
    let b = SYL.len() as u64;
    let mut s = String::new();
    s.push_str(SYL[(i % b) as usize]);
    s.push_str(SYL[((i / b) % b) as usize]);
    if i >= b * b {
        s.push_str(SYL[((i / (b * b)) % b) as usize]);
    }
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

fn phrase(r: &mut Rng, max_words: u64) -> String {
    (0..=if max_words == 0 {
        0
    } else {
        r.below(max_words)
    })
        .map(|_| word(r.zipf(VOCAB)))
        .collect::<Vec<_>>()
        .join(" ")
}

const GENRES: &[&str] = &[
    "House",
    "Deep House",
    "Techno",
    "Drum & Bass",
    "Disco",
    "Hip Hop",
    "Trance",
    "Ambient",
    "Funk",
    "Garage",
    "Breaks",
    "Electro",
    "Pop",
    "Reggae",
    "Soul",
    "Jazz",
];
const FORMATS: &[&str] = &["mp3", "flac", "wav", "m4a", "aiff"];

struct Meta {
    title: String,
    artist: String,
    duration_ms: i64,
    size: i64,
    partial: [u8; 16],
    full: [u8; 16],
}

fn rand_hash(r: &mut Rng) -> [u8; 16] {
    let mut h = [0u8; 16];
    for c in h.chunks_mut(8) {
        c.copy_from_slice(&r.next().to_le_bytes());
    }
    h
}

fn fresh_meta(r: &mut Rng) -> Meta {
    Meta {
        title: phrase(r, 3),
        artist: phrase(r, 1),
        duration_ms: 120_000 + r.below(400_000) as i64,
        size: 1_000_000 + r.below(20_000_000) as i64,
        partial: rand_hash(r),
        full: rand_hash(r),
    }
}

/// Picks the next track's metadata: ~2 % exact duplicates, ~3 % fuzzy duplicates, rest fresh.
fn next_meta(r: &mut Rng, metas: &[Meta]) -> Meta {
    let i = metas.len();
    if i > 100 && r.below(50) == 0 {
        let o = &metas[r.below(i as u64) as usize];
        return Meta {
            title: o.title.clone(),
            artist: o.artist.clone(),
            duration_ms: o.duration_ms,
            size: o.size,
            partial: o.partial,
            full: o.full,
        };
    }
    if i > 100 && r.below(33) == 0 {
        let o = &metas[r.below(i as u64) as usize];
        let title = match r.below(3) {
            0 => format!("{} (Original Mix)", o.title),
            1 => o.title.to_uppercase(),
            _ => format!("{} {}", o.title, word(r.zipf(VOCAB))),
        };
        return Meta {
            title,
            artist: o.artist.clone(),
            duration_ms: o.duration_ms + r.below(800) as i64,
            size: 1_000_000 + r.below(20_000_000) as i64,
            partial: rand_hash(r),
            full: rand_hash(r),
        };
    }
    fresh_meta(r)
}

/// Builds `<dir>/library-<n>.db`. Skips work when it already exists.
pub(crate) fn library(dir: &Path, n: usize) -> Res<PathBuf> {
    let path = dir.join(format!("library-{n}.db"));
    if path.exists() {
        println!("library {} already exists", path.display());
        return Ok(path);
    }
    let t = Instant::now();
    let tmp = dir.join(format!("library-{n}.db.part"));
    for ext in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(format!("{}{ext}", tmp.display()));
    }
    let db = Db::open(&tmp)?;
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut metas: Vec<Meta> = Vec::with_capacity(n);
    db.write(|tx| {
        let mut st = tx.prepare(
            "INSERT INTO track (path, path_lc, title, artist, album, label, genre, bpm, key_camelot,
               duration_ms, bitrate, year, rating, format, date_added, date_modified, missing,
               date_archived, play_count, last_played, energy, file_size, file_mtime, comment,
               hash_partial, file_hash)
             VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14, ?15,
               ?16, ?17, ?18, ?19, ?20, ?14, ?21, ?22, ?23)",
        )?;
        for i in 0..n {
            let meta = next_meta(&mut r, &metas);
            let p = format!(
                "/music/{}/{}/{i}.{}",
                phrase(&mut r, 0),
                phrase(&mut r, 0),
                FORMATS[r.below(5) as usize]
            );
            let bpm: Option<f64> = (r.below(10) != 0).then(|| 80.0 + r.below(9000) as f64 / 100.0);
            let played: Option<i64> =
                (r.below(3) == 0).then(|| 1_600_000_000_000 + r.below(100_000_000_000) as i64);
            let archived: Option<i64> = (r.below(20) == 0).then_some(1_700_000_000_000);
            st.execute(params![
                p,
                meta.title,
                meta.artist,
                phrase(&mut r, 2),
                phrase(&mut r, 1),
                GENRES[r.below(GENRES.len() as u64) as usize],
                bpm,
                format!(
                    "{}{}",
                    1 + r.below(12),
                    if r.below(2) == 0 { 'A' } else { 'B' }
                ),
                meta.duration_ms,
                [128, 192, 256, 320, 1411][r.below(5) as usize],
                1990 + r.below(35) as i64,
                r.below(6) as i64,
                FORMATS[r.below(5) as usize],
                1_500_000_000_000 + r.below(200_000_000_000) as i64,
                i64::from(r.below(50) == 0),
                archived,
                r.below(30) as i64,
                played,
                1 + r.below(10) as i64,
                meta.size,
                phrase(&mut r, 5),
                meta.partial.as_slice(),
                meta.full.as_slice(),
            ])?;
            metas.push(meta);
        }
        for p in 1..=40_i64 {
            tx.execute(
                "INSERT INTO playlist (name, kind, created_at, updated_at)
                 VALUES (?1, 'playlist', 0, 0)",
                params![format!("Playlist {p}")],
            )?;
            tx.execute(
                "INSERT INTO playlist_track (playlist_id, track_id, position)
                 SELECT ?1, id, row_number() OVER (ORDER BY id * 7919 % 100003) - 1 FROM track
                 WHERE id % (?1 + 2) = 0",
                params![p],
            )?;
        }
        Ok(())
    })?;
    db.optimize()?;
    drop(db);
    for ext in ["", "-wal", "-shm"] {
        let from = format!("{}{ext}", tmp.display());
        if Path::new(&from).exists() {
            fs::rename(&from, format!("{}{ext}", path.display()))?;
        }
    }
    println!(
        "generated {n} tracks in {:.1}s -> {}",
        t.elapsed().as_secs_f64(),
        path.display()
    );
    Ok(path)
}

fn info_chunk(out: &mut Vec<u8>, id: [u8; 4], text: &str) {
    let mut data = text.as_bytes().to_vec();
    data.push(0);
    out.extend_from_slice(&id);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
}

/// One tiny valid WAV (8 kHz mono 8-bit, ~0.1 s) with RIFF INFO tags.
fn wav(i: usize) -> Vec<u8> {
    let mut r = Rng(0x1234_5678_9ABC_DEF1 ^ (i as u64 + 1).wrapping_mul(0x9E37_79B9));
    let mut info = b"INFO".to_vec();
    info_chunk(&mut info, *b"INAM", &phrase(&mut r, 3));
    info_chunk(&mut info, *b"IART", &phrase(&mut r, 1));
    info_chunk(&mut info, *b"IPRD", &phrase(&mut r, 2));
    info_chunk(
        &mut info,
        *b"IGNR",
        GENRES[r.below(GENRES.len() as u64) as usize],
    );
    info_chunk(&mut info, *b"ICRD", &(1990 + r.below(35)).to_string());
    info_chunk(&mut info, *b"ICMT", &phrase(&mut r, 4));
    let samples = 800usize + (i % 64);
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes()); // PCM
    fmt.extend_from_slice(&1u16.to_le_bytes()); // mono
    fmt.extend_from_slice(&8000u32.to_le_bytes());
    fmt.extend_from_slice(&8000u32.to_le_bytes());
    fmt.extend_from_slice(&1u16.to_le_bytes());
    fmt.extend_from_slice(&8u16.to_le_bytes());
    let mut body = b"WAVE".to_vec();
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    body.extend_from_slice(&fmt);
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(samples as u32).to_le_bytes());
    body.extend((0..samples).map(|k| 128 + ((k * 7) % 40) as u8));
    if samples % 2 == 1 {
        body.push(0);
    }
    body.extend_from_slice(b"LIST");
    body.extend_from_slice(&(info.len() as u32).to_le_bytes());
    body.extend_from_slice(&info);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// `<dir>/files-<m>/NNNN/NNNNNNN.wav`. Skips work when a previous run completed.
pub(crate) fn audio_files(dir: &Path, m: usize) -> Res<PathBuf> {
    let root = dir.join(format!("files-{m}"));
    if root.join("done").exists() {
        println!("files {} already exist", root.display());
        return Ok(root);
    }
    let t = Instant::now();
    fs::create_dir_all(&root)?;
    for d in 0..m.div_ceil(200) {
        fs::create_dir_all(root.join(format!("{d:04}")))?;
    }
    (0..m).into_par_iter().try_for_each(|i| {
        fs::write(
            root.join(format!("{:04}", i / 200))
                .join(format!("{i:07}.wav")),
            wav(i),
        )
    })?;
    fs::write(root.join("done"), b"")?;
    println!(
        "generated {m} WAV files in {:.1}s -> {}",
        t.elapsed().as_secs_f64(),
        root.display()
    );
    Ok(root)
}

//! Overview waveform (ANA-01, overview only): 1000 columns × 3 bands × (peak, RMS), u8-quantized.
//!
//! Bands come from 2nd-order biquads on the mono mix (no FFT): low = low-pass 200 Hz,
//! high = high-pass 2.5 kHz, mid = what's left. Cached as a small zstd file keyed by track and
//! invalidated when the audio file's size or mtime changes.

use std::{
    fs::File,
    panic::AssertUnwindSafe,
    time::{Duration, Instant},
};

use serde::Serialize;
use specta::Type;

use crate::decode::{DecodeError, Next, Source};

pub const COLUMNS: usize = 1000;
/// Values per column: low peak, low RMS, mid peak, mid RMS, high peak, high RMS.
pub const PER_COLUMN: usize = 6;
/// SECURITY.md §3: per-file decode time budget.
pub const TIME_BUDGET: Duration = Duration::from_secs(30);

const LOW_HZ: f64 = 200.0;
const HIGH_HZ: f64 = 2500.0;
/// Frames summarized per intermediate block before the final 1000-column reduction.
const BLOCK: usize = 256;
const MAGIC: &[u8; 4] = b"CFW1";
const HEADER: usize = 4 + 2 + 8 + 8;
/// Decompressed cache files are tiny; anything bigger is not ours (zip-bomb guard).
const MAX_CACHE_BYTES: usize = 64 * 1024;

/// The overview sent to the UI. `data[c * 6 .. c * 6 + 6]` is column `c`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub columns: u32,
    pub data: Vec<u8>,
}

/// Identity of the audio file the overview was computed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub size: i64,
    pub mtime_ms: i64,
}

/// Decodes the whole file and builds its overview. `cancelled` is polled between packets.
pub fn compute(
    file: File,
    extension: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Overview, DecodeError> {
    std::panic::catch_unwind(AssertUnwindSafe(|| {
        compute_inner(file, extension, cancelled)
    }))
    .map_err(|_| DecodeError::Failed)?
}

fn compute_inner(
    file: File,
    extension: Option<&str>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Overview, DecodeError> {
    let started = Instant::now();
    let mut source = Source::open(file, extension)?;
    let rate = f64::from(source.rate);
    let channels = source.channels;
    let mut low = Biquad::low_pass(LOW_HZ, rate);
    let mut high = Biquad::high_pass(HIGH_HZ, rate);
    let mut blocks: Vec<Stats> = Vec::new();
    let mut current = Stats::default();
    let mut samples = Vec::new();

    loop {
        if cancelled() {
            return Err(DecodeError::Failed);
        }
        if started.elapsed() > TIME_BUDGET {
            return Err(DecodeError::TimedOut);
        }
        samples.clear();
        match source.next(&mut samples) {
            Next::Audio => {}
            Next::Skip => continue,
            Next::End => break,
        }
        for frame in samples.chunks_exact(channels) {
            let x = f64::from(frame.iter().sum::<f32>()) / channels as f64;
            let l = low.run(x);
            let h = high.run(x);
            current.add([l, x - l - h, h]);
            if current.frames == BLOCK {
                blocks.push(std::mem::take(&mut current));
            }
        }
    }
    if current.frames > 0 {
        blocks.push(current);
    }
    if blocks.is_empty() {
        return Err(DecodeError::Unsupported);
    }
    Ok(reduce(&blocks))
}

/// Merges blocks into exactly `COLUMNS` columns and quantizes them.
fn reduce(blocks: &[Stats]) -> Overview {
    let mut data = Vec::with_capacity(COLUMNS * PER_COLUMN);
    for c in 0..COLUMNS {
        let start = c * blocks.len() / COLUMNS;
        let end = ((c + 1) * blocks.len() / COLUMNS)
            .max(start + 1)
            .min(blocks.len());
        let mut col = Stats::default();
        for b in blocks.get(start..end).unwrap_or_default() {
            col.merge(b);
        }
        for band in 0..3 {
            data.push(quantize(col.peak[band]));
            data.push(quantize(col.rms(band)));
        }
    }
    Overview {
        columns: u32::try_from(COLUMNS).unwrap_or(u32::MAX),
        data,
    }
}

fn quantize(v: f64) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped to 0..=255
    let q = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    q
}

#[derive(Debug, Default, Clone, Copy)]
struct Stats {
    peak: [f64; 3],
    sum_sq: [f64; 3],
    frames: usize,
}

impl Stats {
    fn add(&mut self, bands: [f64; 3]) {
        for (i, v) in bands.into_iter().enumerate() {
            self.peak[i] = self.peak[i].max(v.abs());
            self.sum_sq[i] += v * v;
        }
        self.frames += 1;
    }
    fn merge(&mut self, other: &Self) {
        for i in 0..3 {
            self.peak[i] = self.peak[i].max(other.peak[i]);
            self.sum_sq[i] += other.sum_sq[i];
        }
        self.frames += other.frames;
    }
    fn rms(&self, band: usize) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            (self.sum_sq[band] / self.frames as f64).sqrt()
        }
    }
}

/// RBJ cookbook biquad, transposed direct form II.
#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b0: b[0] / a[0],
            b1: b[1] / a[0],
            b2: b[2] / a[0],
            a1: a[1] / a[0],
            a2: a[2] / a[0],
            z1: 0.0,
            z2: 0.0,
        }
    }
    fn coeffs(hz: f64, rate: f64) -> (f64, f64) {
        let w0 = std::f64::consts::TAU * (hz / rate).min(0.49);
        // Q = 1/sqrt(2): Butterworth.
        (w0.cos(), w0.sin() / std::f64::consts::SQRT_2)
    }
    fn low_pass(hz: f64, rate: f64) -> Self {
        let (cos, alpha) = Self::coeffs(hz, rate);
        Self::new(
            [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0],
            [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
        )
    }
    fn high_pass(hz: f64, rate: f64) -> Self {
        let (cos, alpha) = Self::coeffs(hz, rate);
        Self::new(
            [
                f64::midpoint(1.0, cos),
                -(1.0 + cos),
                f64::midpoint(1.0, cos),
            ],
            [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
        )
    }
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Cache file bytes: zstd(magic, columns, file size, file mtime, data).
pub fn encode(overview: &Overview, stamp: FileStamp) -> std::io::Result<Vec<u8>> {
    let mut raw = Vec::with_capacity(HEADER + overview.data.len());
    raw.extend_from_slice(MAGIC);
    raw.extend_from_slice(
        &u16::try_from(overview.columns)
            .unwrap_or(u16::MAX)
            .to_le_bytes(),
    );
    raw.extend_from_slice(&stamp.size.to_le_bytes());
    raw.extend_from_slice(&stamp.mtime_ms.to_le_bytes());
    raw.extend_from_slice(&overview.data);
    zstd::bulk::compress(&raw, 3)
}

/// Parses a cache file; `None` when it's damaged, foreign, or for another version of the file.
pub fn decode(bytes: &[u8], expected: FileStamp) -> Option<Overview> {
    let raw = zstd::bulk::decompress(bytes, MAX_CACHE_BYTES).ok()?;
    let (head, data) = raw.split_at_checked(HEADER)?;
    if &head[..4] != MAGIC {
        return None;
    }
    let columns = u16::from_le_bytes(head[4..6].try_into().ok()?);
    let size = i64::from_le_bytes(head[6..14].try_into().ok()?);
    let mtime_ms = i64::from_le_bytes(head[14..22].try_into().ok()?);
    if (FileStamp { size, mtime_ms }) != expected || data.len() != usize::from(columns) * PER_COLUMN
    {
        return None;
    }
    Some(Overview {
        columns: u32::from(columns),
        data: data.to_vec(),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn cache_round_trip_and_stamp_check() {
        let ov = Overview {
            columns: 2,
            data: (0..12).collect(),
        };
        let stamp = FileStamp {
            size: 10,
            mtime_ms: 20,
        };
        let bytes = encode(&ov, stamp).unwrap();
        assert_eq!(decode(&bytes, stamp), Some(ov));
        assert_eq!(decode(&bytes, FileStamp { size: 11, ..stamp }), None);
        assert_eq!(decode(b"garbage", stamp), None);
    }

    #[test]
    fn bands_split_low_and_high_tones() {
        let rate = 44_100.0;
        let mut low = Biquad::low_pass(LOW_HZ, rate);
        let mut high = Biquad::high_pass(HIGH_HZ, rate);
        let (mut bass, mut treble) = (Stats::default(), Stats::default());
        for i in 0..44_100 {
            let t = f64::from(i) / rate;
            let x = (t * 60.0 * std::f64::consts::TAU).sin();
            let (l, h) = (low.run(x), high.run(x));
            bass.add([l, x - l - h, h]);
        }
        let (mut low, mut high) = (
            Biquad::low_pass(LOW_HZ, rate),
            Biquad::high_pass(HIGH_HZ, rate),
        );
        for i in 0..44_100 {
            let t = f64::from(i) / rate;
            let x = (t * 8000.0 * std::f64::consts::TAU).sin();
            let (l, h) = (low.run(x), high.run(x));
            treble.add([l, x - l - h, h]);
        }
        assert!(bass.rms(0) > 0.6 && bass.rms(2) < 0.05, "60 Hz is low band");
        assert!(
            treble.rms(2) > 0.6 && treble.rms(0) < 0.05,
            "8 kHz is high band"
        );
    }
}

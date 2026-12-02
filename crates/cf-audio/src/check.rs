//! Broken-file scan (LIB-20): a full decode that discards samples and classifies the file.
//! Audio files are hostile input (SECURITY.md §3): time budget, `catch_unwind`, and no OS error
//! text or path ever leaves this module (`detail` is a fixed machine code).
//!
//! Thresholds:
//! * **Corrupt**: more than 3 bad packets *and* more than 0.5 % of all packets. MP3s often carry
//!   one bad first frame, so a few isolated errors stay `Ok`.
//! * **Truncated**: the container declares a frame count and fewer than 97 % were decoded, or an
//!   IO error ends the stream early.
//! * **Unreadable**: cannot be opened/probed, no audio track, unsupported codec.
//! * **Timeout**: elapsed time exceeded the budget (checked every packet).

use std::{
    fs::File,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    time::{Duration, Instant},
};

use crate::decode::{Source, Step};

/// Bad packets in a row (no audio decoded between them) after which the file is corrupt.
const MAX_BAD_STREAK: u32 = 1000;
const MAX_TOLERATED_ERRORS: u64 = 3;
/// Bad-packet ratio (per mille) above which, together with the count, a file is corrupt.
const CORRUPT_PER_MILLE: u64 = 5;
/// Decoded length must reach this share (percent) of the declared length.
const TRUNCATED_BELOW_PERCENT: u64 = 97;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Corrupt,
    Truncated,
    Unreadable,
    Timeout,
}

impl CheckStatus {
    /// The value stored in `track_check.status`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Corrupt => "corrupt",
            Self::Truncated => "truncated",
            Self::Unreadable => "unreadable",
            Self::Timeout => "timeout",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckOutcome {
    pub status: CheckStatus,
    /// Short machine code, never an OS error string or a path.
    pub detail: Option<&'static str>,
    /// Decoded audio length in ms, when known.
    pub decoded_ms: Option<i64>,
}

impl CheckOutcome {
    fn new(status: CheckStatus, detail: Option<&'static str>, decoded_ms: Option<i64>) -> Self {
        Self {
            status,
            detail,
            decoded_ms,
        }
    }
}

/// Decodes the whole file within `budget` and classifies it. Pure and single-threaded; the caller
/// parallelizes.
pub fn check_file(path: &Path, budget: Duration) -> CheckOutcome {
    catch_unwind(AssertUnwindSafe(|| run(path, budget)))
        .unwrap_or_else(|_| CheckOutcome::new(CheckStatus::Corrupt, Some("decoder_panic"), None))
}

fn run(path: &Path, budget: Duration) -> CheckOutcome {
    let start = Instant::now();
    let unreadable = |d| CheckOutcome::new(CheckStatus::Unreadable, Some(d), None);
    let Ok(file) = File::open(path) else {
        return unreadable("open_failed");
    };
    let ext = path.extension().and_then(|e| e.to_str());
    let Ok(mut source) = Source::open(file, ext) else {
        return unreadable("unsupported");
    };
    let rate = u64::from(source.rate).max(1);
    let to_ms = |frames: u64| i64::try_from(frames.saturating_mul(1000) / rate).ok();

    let (mut frames, mut packets, mut bad) = (0u64, 0u64, 0u64);
    let mut io_error = false;
    // Consecutive bad packets with no audio in between: a demuxer that keeps failing at the same
    // spot would otherwise spin until the time budget and be filed as a timeout.
    let mut streak = 0u32;
    loop {
        if start.elapsed() > budget {
            return CheckOutcome::new(CheckStatus::Timeout, Some("budget_exceeded"), to_ms(frames));
        }
        match source.check_next() {
            Step::Frames(n) => {
                packets += 1;
                frames += n;
                streak = 0;
            }
            Step::Other => {}
            Step::Bad => {
                packets += 1;
                bad += 1;
                streak += 1;
                if streak > MAX_BAD_STREAK {
                    return CheckOutcome::new(
                        CheckStatus::Corrupt,
                        Some("demux_errors"),
                        to_ms(frames),
                    );
                }
            }
            Step::Io => {
                io_error = true;
                break;
            }
            Step::Fatal => {
                return CheckOutcome::new(
                    CheckStatus::Corrupt,
                    Some("decoder_failed"),
                    to_ms(frames),
                );
            }
            Step::End => break,
        }
    }
    let decoded_ms = to_ms(frames);
    if io_error {
        return CheckOutcome::new(CheckStatus::Truncated, Some("io_error"), decoded_ms);
    }
    if bad > MAX_TOLERATED_ERRORS && bad * 1000 > packets * CORRUPT_PER_MILLE {
        return CheckOutcome::new(CheckStatus::Corrupt, Some("decode_errors"), decoded_ms);
    }
    let short = source.declared_frames.is_some_and(|d| {
        d > 0 && frames.saturating_mul(100) < d.saturating_mul(TRUNCATED_BELOW_PERCENT)
    });
    if short {
        return CheckOutcome::new(CheckStatus::Truncated, Some("short_stream"), decoded_ms);
    }
    if frames == 0 {
        return CheckOutcome::new(CheckStatus::Corrupt, Some("no_audio"), decoded_ms);
    }
    CheckOutcome::new(CheckStatus::Ok, None, decoded_ms)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn wav(frames: u32) -> Vec<u8> {
        let data = frames * 2;
        let mut v = b"RIFF".to_vec();
        v.extend((36 + data).to_le_bytes());
        v.extend(b"WAVEfmt ");
        v.extend(16u32.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend(8000u32.to_le_bytes());
        v.extend(16000u32.to_le_bytes());
        v.extend(2u16.to_le_bytes());
        v.extend(16u16.to_le_bytes());
        v.extend(b"data");
        v.extend(data.to_le_bytes());
        v.extend((0..frames).flat_map(|i| (i16::try_from(i % 100).unwrap() * 100).to_le_bytes()));
        v
    }

    #[test]
    fn wav_ok_then_truncated() {
        let dir = std::env::temp_dir().join(format!("cf-check-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("a.wav");
        let cut = dir.join("b.wav");
        let bytes = wav(40_000);
        std::fs::write(&good, &bytes).unwrap();
        std::fs::write(&cut, &bytes[..bytes.len() / 2]).unwrap();
        let b = Duration::from_secs(10);
        assert_eq!(check_file(&good, b).status, CheckStatus::Ok);
        assert_eq!(check_file(&cut, b).status, CheckStatus::Truncated);
        assert_eq!(
            check_file(&dir.join("missing.wav"), b).status,
            CheckStatus::Unreadable
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}

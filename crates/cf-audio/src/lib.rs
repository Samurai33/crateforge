//! Decoding, waveforms, BPM/beatgrid, key, energy, cue generation, fingerprints.
#![forbid(unsafe_code)]

pub mod check;
mod decode;
pub mod player;
pub mod waveform;

pub use check::{CheckOutcome, CheckStatus, check_file};
pub use decode::DecodeError;

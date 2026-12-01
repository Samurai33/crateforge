//! Decoding, waveforms, BPM/beatgrid, key, energy, cue generation, fingerprints.
#![forbid(unsafe_code)]

mod decode;
pub mod player;

pub use decode::DecodeError;

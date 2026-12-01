//! Audio tag reading/writing, normalization and Smart Fixes.
#![forbid(unsafe_code)]

pub mod read;

pub use read::{ReadError, TrackTags, init_limits, read_tags};

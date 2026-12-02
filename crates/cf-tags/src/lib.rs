//! Audio tag reading/writing, normalization and Smart Fixes.
#![forbid(unsafe_code)]

pub mod art;
pub mod cleanup;
pub mod encoder;
pub mod fixes;
pub mod read;
pub mod recipe;
pub mod serato;

pub use read::{ReadError, TrackTags, init_limits, read_tags, read_tags_and_cover};

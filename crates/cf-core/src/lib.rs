//! Domain types (Track, Cue, Playlist, …) and the API error contract. No IO.
#![forbid(unsafe_code)]

pub mod color;
pub mod error;
pub mod key;
pub mod offsets;
pub mod snapshot;
pub mod time;

pub use error::{ApiError, ErrorCode};

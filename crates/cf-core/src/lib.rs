//! Domain types (Track, Cue, Playlist, …) and the API error contract. No IO.
#![forbid(unsafe_code)]

pub mod error;

pub use error::{ApiError, ErrorCode};

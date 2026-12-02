//! DJ software adapters: Rekordbox, Serato, Traktor, Engine DJ, VirtualDJ, Mixxx.
//!
//! Each format module reads a file into a [`cf_core::snapshot::Snapshot`] and writes one back.
//! Every input is hostile (SECURITY.md §3): size and depth limits from
//! [`cf_core::snapshot::limits`], no DOCTYPE, no panics.
#![forbid(unsafe_code)]

pub mod apple;
pub mod error;
pub mod folders;
pub mod m3u;
pub use cf_core::offsets;
pub mod rekordbox;
pub mod serato;
pub mod sync;
pub mod traktor;

pub use error::FormatError;

//! Filesystem walking, watch folders, hashing and the `fs_guard` path policy.
#![forbid(unsafe_code)]

pub mod fs_guard;
pub mod hash;
pub mod import;
pub mod relocate;
pub mod remap;
pub mod walk;

pub use fs_guard::{GuardedPath, PathError, PathPolicy};

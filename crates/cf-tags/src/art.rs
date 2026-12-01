//! Album-art thumbnails (LIB-09 read side). Embedded pictures are hostile input (SECURITY.md §3):
//! at most 20 MiB in, decoder allocations capped, dimensions bounded, panics caught. The cache is
//! content-addressed by the SHA-256 of the original picture, so tracks of one album share a file.

use std::{io::Cursor, panic::AssertUnwindSafe};

use image::{ImageReader, Limits, codecs::jpeg::JpegEncoder};
use sha2::{Digest, Sha256};

/// SECURITY.md §3: embedded art cap.
pub const MAX_PICTURE_BYTES: usize = 20 * 1024 * 1024;
/// Longest edge of the cached thumbnail (the UI shows it at 36–160 px, 2x for high-DPI screens).
pub const THUMB_PX: u32 = 256;
const JPEG_QUALITY: u8 = 85;
const MAX_DIMENSION: u32 = 10_000;
/// SECURITY.md §3: any decompressed blob ≤ 64 MiB.
const MAX_DECODE_ALLOC: u64 = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    #[error("picture is too large")]
    TooLarge,
    #[error("picture could not be decoded")]
    Undecodable,
}

/// Lowercase hex SHA-256 of the original picture bytes: the cache key and the `art_sha` column.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in &digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Decodes a JPEG/PNG/WebP picture and returns a JPEG thumbnail at most `THUMB_PX` on its longest
/// edge.
pub fn thumbnail(picture: &[u8]) -> Result<Vec<u8>, ArtError> {
    if picture.len() > MAX_PICTURE_BYTES {
        return Err(ArtError::TooLarge);
    }
    std::panic::catch_unwind(AssertUnwindSafe(|| thumbnail_inner(picture)))
        .map_err(|_| ArtError::Undecodable)?
}

fn thumbnail_inner(picture: &[u8]) -> Result<Vec<u8>, ArtError> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    let mut reader = ImageReader::new(Cursor::new(picture))
        .with_guessed_format()
        .map_err(|_| ArtError::Undecodable)?;
    reader.limits(limits);
    let image = reader.decode().map_err(|_| ArtError::Undecodable)?;
    let thumb = image.thumbnail(THUMB_PX, THUMB_PX).to_rgb8();
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
        .encode_image(&thumb)
        .map_err(|_| ArtError::Undecodable)?;
    Ok(out)
}

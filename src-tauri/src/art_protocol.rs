//! `cfart://` — serves cached album-art thumbnails to the webview (SECURITY.md §2).
//!
//! The webview never gets `file://` or a filesystem-wide asset scope. It can only request
//! `cfart://localhost/<sha256-hex>.<jpg|png|webp>` (`http://cfart.localhost/…` on Windows), and
//! the handler only reads that exact file name from `<app cache>/art/`. Because the name is
//! validated against a strict pattern, no request can address any other file.

use std::path::{Path, PathBuf};

use tauri::{
    Manager, Runtime, UriSchemeContext, UriSchemeResponder,
    http::{Request, Response, StatusCode, header},
};

pub(crate) const SCHEME: &str = "cfart";

/// Embedded art is capped at 20 MiB when imported (SECURITY.md §3); thumbnails are far smaller.
const MAX_BYTES: u64 = 20 * 1024 * 1024;

pub(crate) fn handle<R: Runtime>(
    ctx: &UriSchemeContext<'_, R>,
    request: &Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let art_dir = ctx
        .app_handle()
        .path()
        .app_cache_dir()
        .map(|d| d.join("art"));
    let name = request.uri().path().trim_start_matches('/').to_owned();
    // File IO off the webview's thread.
    tauri::async_runtime::spawn_blocking(move || {
        let response = match (art_dir, valid_name(&name)) {
            (Ok(dir), Some(mime)) => read(&dir.join(&name), mime),
            (Err(_), _) => status(StatusCode::INTERNAL_SERVER_ERROR),
            (_, None) => status(StatusCode::BAD_REQUEST),
        };
        responder.respond(response);
    });
}

/// `<64 lowercase hex>.<ext>` → content type; anything else → `None`.
fn valid_name(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.split_once('.')?;
    let is_hash = stem.len() == 64 && stem.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !is_hash {
        return None;
    }
    match ext {
        "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn read(path: &Path, mime: &'static str) -> Response<Vec<u8>> {
    let path: PathBuf = path.to_owned();
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES => match std::fs::read(&path) {
            Ok(bytes) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(
                    header::CACHE_CONTROL,
                    "private, max-age=31536000, immutable",
                )
                .header("X-Content-Type-Options", "nosniff")
                .body(bytes)
                .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
            Err(_) => status(StatusCode::NOT_FOUND),
        },
        _ => status(StatusCode::NOT_FOUND),
    }
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = code;
    response
}

#[cfg(test)]
mod tests {
    use super::valid_name;

    #[test]
    fn only_hash_names_are_served() {
        let h = "a".repeat(64);
        assert_eq!(valid_name(&format!("{h}.jpg")), Some("image/jpeg"));
        assert_eq!(valid_name(&format!("{h}.exe")), None);
        assert_eq!(valid_name(&format!("{}.jpg", "A".repeat(64))), None);
        assert_eq!(valid_name("../../etc/passwd"), None);
        assert_eq!(valid_name(&format!("{h}.jpg/../x")), None);
        assert_eq!(valid_name(&format!("x/{h}.jpg")), None);
    }
}

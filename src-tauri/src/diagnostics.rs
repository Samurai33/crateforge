//! Local diagnostic bundle (SYS-10): a JSON file the user saves and sends by hand — nothing is
//! ever uploaded. Holds versions, counts, settings, the last sync and job outcomes and the
//! recent log lines, with the home folder, the user name and every other absolute path redacted.

// Tauri's command macro injects `State<'_, T>` by value; taking a reference is not supported.
#![allow(clippy::needless_pass_by_value)]

use std::{
    collections::VecDeque,
    fmt::Write as _,
    io::Write as _,
    path::Path,
    sync::{Mutex, PoisonError},
};

use cf_core::{ApiError, ErrorCode, time::now_ms};
use serde_json::{Value, json};
use tauri::{Manager as _, State};
use tracing::{Event, Subscriber, field::Visit};
use tracing_subscriber::{Layer, layer::Context};

use crate::{commands::join_error, state::AppState};

/// Log lines kept in memory.
const MAX_LINES: usize = 2000;
/// One line is cut here so a huge message can't fill the buffer.
const MAX_LINE: usize = 1000;

static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

fn log_lines() -> Vec<String> {
    LOG.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .cloned()
        .collect()
}

/// A `tracing` layer that keeps the last [`MAX_LINES`] events in memory.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct LogLayer;

struct LineVisitor(String);

impl Visit for LineVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let sep = if self.0.is_empty() { "" } else { " " };
        if field.name() == "message" {
            let _ = write!(self.0, "{sep}{value:?}");
        } else {
            let _ = write!(self.0, "{sep}{}={value:?}", field.name());
        }
    }
}

impl<S: Subscriber> Layer<S> for LogLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let mut visitor = LineVisitor(String::new());
        event.record(&mut visitor);
        let mut line = format!(
            "{} {:5} {}: {}",
            now_ms(),
            meta.level(),
            meta.target(),
            visitor.0
        );
        if line.len() > MAX_LINE {
            let mut end = MAX_LINE;
            while !line.is_char_boundary(end) {
                end -= 1;
            }
            line.truncate(end);
        }
        let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
        if log.len() >= MAX_LINES {
            log.pop_front();
        }
        log.push_back(line);
    }
}

/// Replaces the home folder and the OS user name, then cuts every remaining absolute path down
/// to its file name.
struct Redactor {
    home: Option<String>,
    user: Option<String>,
}

impl Redactor {
    fn from_env() -> Self {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let home = get("USERPROFILE").or_else(|| get("HOME"));
        let user = get("USERNAME")
            .or_else(|| get("USER"))
            .or_else(|| {
                home.as_deref()
                    .and_then(|h| h.rsplit(['/', '\\']).next())
                    .map(str::to_owned)
            })
            .filter(|u| !u.is_empty());
        Self { home, user }
    }

    fn redact(&self, text: &str) -> String {
        // Paths first: once the home folder became `~`, the folders below it would be kept.
        let mut out = strip_paths(text);
        if let Some(home) = &self.home {
            // Both slash styles: logs and settings may hold either.
            for variant in [
                home.clone(),
                home.replace('\\', "/"),
                home.replace('/', "\\"),
            ] {
                out = replace_ci(&out, &variant, "~", false);
            }
        }
        if let Some(user) = &self.user {
            out = replace_ci(&out, user, "<user>", true);
        }
        out
    }

    fn value(&self, v: &mut Value) {
        match v {
            Value::String(s) => *s = self.redact(s),
            Value::Array(a) => a.iter_mut().for_each(|x| self.value(x)),
            Value::Object(o) => o.iter_mut().for_each(|(_, x)| self.value(x)),
            _ => {}
        }
    }
}

/// Case-insensitive replace; `whole` = only where the match is not part of a longer word.
fn replace_ci(text: &str, needle: &str, with: &str, whole: bool) -> String {
    if needle.is_empty() {
        return text.to_owned();
    }
    let hay: Vec<char> = text.chars().collect();
    let pat: Vec<char> = needle.chars().collect();
    let eq = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < hay.len() {
        let end = i + pat.len();
        let hit = end <= hay.len()
            && hay[i..end].iter().zip(&pat).all(|(a, b)| eq(*a, *b))
            && (!whole || ((i == 0 || !word(hay[i - 1])) && (end == hay.len() || !word(hay[end]))));
        if hit {
            out.push_str(with);
            i = end;
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// Does an absolute path start at `i`? Needs a boundary before it, so `and/or` and `https://x`
/// are left alone.
fn path_starts(c: &[char], i: usize) -> bool {
    let boundary = i == 0
        || matches!(
            c[i - 1],
            ' ' | '\t' | '\n' | '"' | '\'' | '=' | '(' | '[' | '{' | ',' | '<'
        )
        // `key:/path` is a path, `https://x` is not.
        || (c[i - 1] == ':' && c[i] == '/' && c.get(i + 1) != Some(&'/'));
    if !boundary {
        return false;
    }
    let at = |k: usize| c.get(i + k).copied();
    match c[i] {
        '/' => at(1).is_some_and(|n| n.is_alphanumeric() || matches!(n, '.' | '_' | '/')),
        '\\' => at(1) == Some('\\'),
        '~' => matches!(at(1), Some('/' | '\\')),
        l if l.is_ascii_alphabetic() => at(1) == Some(':') && matches!(at(2), Some('\\' | '/')),
        _ => false,
    }
}

/// `<file>.<ext>` (extension lowercased, at most 8 chars) or `<file>`.
fn anon_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 8
                && ext.chars().all(|ch| ch.is_ascii_alphanumeric()) =>
        {
            format!("<file>.{}", ext.to_ascii_lowercase())
        }
        _ => "<file>".to_owned(),
    }
}

/// Replaces every absolute path with `<file>.<ext>` (a file name is often "Artist - Title", so only
/// the extension survives); the path runs to the next quote or the end of the line, so names with spaces don't leak their folders.
fn strip_paths(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        if path_starts(&c, i) {
            let mut end = i;
            while end < c.len() && !matches!(c[end], '"' | '\'' | '\n' | '<' | '>' | '|' | ')') {
                end += 1;
            }
            let path = &c[i..end];
            let name_at = path
                .iter()
                .rposition(|ch| matches!(ch, '/' | '\\'))
                .map_or(0, |p| p + 1);
            let name: String = path[name_at..].iter().collect();
            out.push_str(&anon_name(&name));
            i = end;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// `yyyy-mm-dd` (UTC) of an epoch-ms timestamp (civil-from-days).
fn ymd(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn counts(db: &cf_db::Db) -> cf_db::Result<Value> {
    db.read(|c| {
        let one = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0));
        Ok(json!({
            "schemaVersion": one("PRAGMA user_version")?,
            "tracks": one("SELECT count(*) FROM track")?,
            "missing": one("SELECT count(*) FROM track WHERE missing = 1")?,
            "archived": one("SELECT count(*) FROM track WHERE date_archived IS NOT NULL")?,
            "playlists": one("SELECT count(*) FROM playlist WHERE deleted_at IS NULL")?,
        }))
    })
}

/// The last sync report without the track names of `remove_in_rekordbox` (only their count).
fn last_report(app: &tauri::AppHandle) -> Value {
    let mut v = serde_json::to_value(crate::sync::sync_last_report(app.state::<AppState>()))
        .unwrap_or_default();
    if let Some(o) = v.as_object_mut() {
        let key = ["remove_in_rekordbox", "removeInRekordbox"]
            .into_iter()
            .find(|k| o.contains_key(*k));
        if let Some(k) = key
            && let Some(list) = o.remove(k)
        {
            let n = list.as_array().map_or(0, Vec::len);
            o.insert("removeInRekordboxCount".into(), json!(n));
        }
    }
    v
}

fn bundle(app: &tauri::AppHandle) -> Value {
    let state = app.state::<AppState>();
    let info = crate::commands::app_info();
    let counts = counts(&state.db).unwrap_or_else(|e| {
        tracing::warn!(error = %e, "diagnostics: counts unavailable");
        Value::Null
    });
    let mut settings = serde_json::to_value(crate::settings::load(&state.db)).unwrap_or_default();
    if let Some(paths) = settings.get_mut("appPaths").and_then(Value::as_array_mut) {
        for p in paths {
            if let Some(path) = p.get_mut("path") {
                *path = Value::String("<redacted>".into());
            }
        }
    }
    let jobs: Vec<Value> = state
        .jobs
        .list()
        .iter()
        .rev()
        .take(50)
        .filter_map(|j| serde_json::to_value(j).ok())
        .collect();
    let sync = json!({
        "source": crate::sync::sync_source(app.state::<AppState>()),
        "lastReport": last_report(app),
        "targets": crate::sync::sync_targets(&app.state::<AppState>()),
    });
    let mut doc = json!({
        "kind": "crateforge-diagnostics",
        "createdAt": now_ms(),
        "app": { "name": info.name, "version": info.version, "os": info.os, "arch": info.arch },
        "library": counts,
        "settings": settings,
        "sync": sync,
        "recentJobs": jobs,
        "log": log_lines(),
    });
    Redactor::from_env().value(&mut doc);
    doc
}

/// Writes `doc` to a temp file next to `target`, then renames it into place.
// No `fs_guard` here: `target` comes from the native save dialog, never from the webview, and
// the regular-file check plus temp file + rename below keep the write safe.
fn write_atomic(target: &Path, doc: &Value) -> Result<(), ApiError> {
    let fail = |e: &dyn std::fmt::Display| {
        tracing::warn!(error = %e, "diagnostics: could not save");
        ApiError::new(ErrorCode::Internal, "The file could not be saved.")
    };
    let dir = target
        .parent()
        .filter(|d| d.is_dir())
        .ok_or_else(|| fail(&"no folder"))?;
    // Never replace a directory or follow a symlink at the destination.
    if let Ok(meta) = std::fs::symlink_metadata(target)
        && !meta.file_type().is_file()
    {
        return Err(fail(&"destination is not a regular file"));
    }
    let tmp = dir.join(format!(".crateforge-diagnostics-{}.tmp", now_ms()));
    let json = serde_json::to_vec_pretty(doc).map_err(|e| fail(&e))?;
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .and_then(|mut f| f.write_all(&json).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&tmp, target));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(&e));
    }
    Ok(())
}

/// Lets the user choose where to save the diagnostic bundle and writes it. Returns the saved
/// file's name (never its folder), `None` = cancelled.
#[tauri::command]
#[specta::specta]
pub(crate) async fn diagnostics_save(
    app_handle: tauri::AppHandle,
    _state: State<'_, AppState>,
) -> Result<Option<String>, ApiError> {
    use tauri_plugin_dialog::DialogExt as _;
    let name = format!("crateforge-diagnostics-{}.json", ymd(now_ms()));
    let dialog = app_handle.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        dialog
            .dialog()
            .file()
            .add_filter("JSON", &["json"])
            .set_file_name(name)
            .blocking_save_file()
    })
    .await
    .map_err(join_error)?;
    let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(None);
    };
    let saved = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || write_atomic(&path, &bundle(&app_handle)))
        .await
        .map_err(join_error)??;
    Ok(Some(saved))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_paths_and_user() {
        let r = Redactor {
            home: Some("C:\\Users\\Dj Bob".into()),
            user: Some("Dj Bob".into()),
        };
        assert_eq!(r.redact("open C:\\Users\\Dj Bob\\x"), "open <file>");
        assert_eq!(
            r.redact("failed D:\\Music\\My Songs\\a.mp3"),
            "failed <file>.mp3"
        );
        assert_eq!(
            r.redact("path=\"/mnt/data/b.flac\" ok"),
            "path=\"<file>.flac\" ok"
        );
        assert_eq!(
            r.redact(r#"C:\Users\Dj Bob\Music\Artist\Album\Artist - Song.MP3" "~/Music/x.flac""#),
            r#"<file>.mp3" "<file>.flac""#
        );
        assert_eq!(
            r.redact("and/or https://x.test 1/2"),
            "and/or https://x.test 1/2"
        );
    }

    #[test]
    fn dates() {
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(1_785_000_000_000), "2026-07-25");
    }
}

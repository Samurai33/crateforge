//! Library import/export of a [`Snapshot`] (sync.md §2 Import mode, §3 identity, §5 cues):
//! merge a DJ app's library into ours without overwriting our edits, and read ours back out for
//! an adapter to write.

use std::collections::HashMap;

use cf_core::{
    color::TrackColor,
    key::{Key, parse_key},
    snapshot::{CueKind, DjApp, GridMarker, SnapCue, SnapNode, SnapTrack, Snapshot, limits},
};
use rusqlite::{
    Connection, OptionalExtension, Transaction, params, params_from_iter, types::Value,
};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{
    Db, DbError, Result,
    history::{FieldSource, TrackField, is_locked, record_source},
};

/// Path prefix under which streaming references (LIB-26) are stored (`track.path` is NOT NULL).
const STREAM_PREFIX: &str = "stream:";
const MAX_LISTS: i64 = 10_000;
const MAX_ENTRIES: usize = 100_000;
const CANCEL_EVERY: usize = 1_000;
/// Names listed in [`ImportReport::lists_updated`].
const MAX_NAMED: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // reason: independent user-facing import switches (SYNC-15)
pub struct ImportOptions {
    /// SYNC-15: only playlists + their tracks (tracks are still matched / added).
    pub playlists_only: bool,
    pub import_cues: bool,
    /// ANA-08: keep our existing beatgrid.
    pub keep_existing_grids: bool,
    /// Never overwrite a non-empty field of ours.
    pub fill_empty_only: bool,
    /// Top-level folder the app's playlists go under (e.g. "Rekordbox").
    pub folder_name: String,
}

#[derive(Debug, Clone, Default, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub added: u32,
    pub matched: u32,
    pub updated: u32,
    pub playlists: u32,
    pub entries: u32,
    pub streaming: u32,
    /// Playlist entries pointing at no track (skipped).
    pub orphans: u32,
    /// The user's own lists (exported earlier) that get tracks added by this import (first 50).
    pub lists_updated: Vec<String>,
}

impl Db {
    /// Dry run: the same counts as [`Db::import_snapshot`], nothing written.
    pub fn preview_snapshot_import(
        &self,
        snap: &Snapshot,
        opts: &ImportOptions,
        now_ms: i64,
    ) -> Result<ImportReport> {
        validate(snap, opts)?;
        self.dry_run(|tx| merge(tx, snap, opts, now_ms, &|| false))
    }

    /// Merges `snap` into the library in one transaction. Not undoable (the caller backs up
    /// first, like folder import).
    pub fn import_snapshot(
        &self,
        snap: &Snapshot,
        opts: &ImportOptions,
        now_ms: i64,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ImportReport> {
        validate(snap, opts)?;
        self.write(|tx| merge(tx, snap, opts, now_ms, cancelled))
    }

    /// Our library (or the given lists with their tracks, folders recursively) for export:
    /// `external_id` = our track id, archived tracks left out, smartlists left out (they have no
    /// stored entries; SYNC-14 compiles them separately). With `target`, each track carries the
    /// app's id from a previous sync as `link_id` (SAFE-12).
    pub fn library_snapshot(
        &self,
        lists: Option<&[i64]>,
        target: Option<DjApp>,
    ) -> Result<Snapshot> {
        self.read(|conn| export(conn, lists, target))
    }

    /// After a successful export of `lists` (or the whole library) to `app`: remember which
    /// lists became top-level there, so re-importing `app` merges them back instead of copying.
    pub fn note_export(&self, app: DjApp, lists: Option<&[i64]>) -> Result<()> {
        self.write(|tx| note_export(tx, app, lists))
    }

    /// Custom tags per track as `(category, tag)`, for exporting them into a text field (TAG-04).
    pub fn tag_pairs(&self) -> Result<HashMap<i64, Vec<(String, String)>>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT tt.track_id, c.name, g.name FROM track_tag tt
                 JOIN tag g ON g.id = tt.tag_id JOIN tag_category c ON c.id = g.category_id
                 ORDER BY tt.track_id, c.sort_index, g.sort_index",
            )?;
            let mut map: HashMap<i64, Vec<(String, String)>> = HashMap::new();
            let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?)))?;
            for row in rows {
                let (id, cat, tag) = row?;
                map.entry(id).or_default().push((cat, tag));
            }
            Ok(map)
        })
    }

    /// "Artist - Title" of archived tracks the app still has (an `app_link`): after a duplicate
    /// merge the user removes these in the app by hand, since XML can't delete (DD-09).
    pub fn archived_linked(&self, app: DjApp) -> Result<Vec<String>> {
        self.read(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT coalesce(t.artist, '') || ' - ' || coalesce(t.title, '') FROM track t
                 JOIN app_link l ON l.track_id = t.id AND l.app = ?1
                 WHERE t.date_archived IS NOT NULL ORDER BY t.artist, t.title LIMIT 10000",
            )?;
            let rows = stmt.query_map([app.key()], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }
}

fn invalid<T>(msg: &'static str) -> Result<T> {
    Err(DbError::Invalid(msg))
}

fn validate(snap: &Snapshot, opts: &ImportOptions) -> Result<()> {
    if opts.folder_name.trim().is_empty() {
        return invalid("folder name is empty");
    }
    if snap.tracks.len() > limits::MAX_TRACKS {
        return invalid("too many tracks");
    }
    for t in &snap.tracks {
        if t.cues.len() > limits::MAX_CUES_PER_TRACK || t.grid.len() > limits::MAX_GRID_MARKERS {
            return invalid("track has too many cues or grid markers");
        }
        let long = |s: &Option<String>| s.as_deref().is_some_and(|s| s.len() > limits::MAX_TEXT);
        if t.external_id.len() > limits::MAX_TEXT || long(&t.path) || long(&t.stream_uri) {
            return invalid("text too long");
        }
    }
    let mut entries = 0;
    for n in &snap.playlists {
        check_node(n, 1, &mut entries)?;
    }
    Ok(())
}

fn check_node(n: &SnapNode, depth: usize, total: &mut usize) -> Result<()> {
    if depth > limits::MAX_DEPTH {
        return invalid("playlists nested too deeply");
    }
    match n {
        SnapNode::Folder { name, children } => {
            if name.len() > limits::MAX_TEXT {
                return invalid("text too long");
            }
            for c in children {
                check_node(c, depth + 1, total)?;
            }
        }
        SnapNode::Playlist { name, entries } => {
            if name.len() > limits::MAX_TEXT {
                return invalid("text too long");
            }
            if entries.len() > MAX_ENTRIES {
                return invalid("a playlist holds at most 100,000 tracks");
            }
            *total += entries.len();
            if *total > limits::MAX_PLAYLIST_ENTRIES {
                return invalid("too many playlist entries");
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- import

fn norm_path(p: &str) -> String {
    p.trim().nfc().collect::<String>().replace('\\', "/")
}

fn text(s: Option<&str>) -> Value {
    match s.map(str::trim) {
        Some(s) if !s.is_empty() => Value::Text(s.to_owned()),
        _ => Value::Null,
    }
}

fn int(v: Option<i64>) -> Value {
    v.map_or(Value::Null, Value::Integer)
}

/// Rounds to whole ms; out-of-range values become `None`.
#[allow(clippy::cast_possible_truncation)] // reason: range-checked just above the cast
fn round_i64(v: f64) -> Option<i64> {
    (v.is_finite() && (0.0..9.0e15).contains(&v)).then(|| v.round() as i64)
}

/// The columns a snapshot track can fill, in a fixed order.
fn fields(t: &SnapTrack) -> Vec<(&'static str, Value)> {
    let key = t.key.as_deref().and_then(parse_key);
    let key_col = |f: fn(&Key) -> &'static str| {
        key.as_ref()
            .map_or(Value::Null, |k| Value::Text(f(k).to_owned()))
    };
    let bpm = t
        .bpm
        .filter(|b| b.is_finite() && *b > 0.0 && *b < 1000.0)
        .map_or(Value::Null, |b| Value::Real((b * 100.0).round() / 100.0));
    vec![
        ("title", text(t.title.as_deref())),
        ("artist", text(t.artist.as_deref())),
        ("remixer", text(t.remixer.as_deref())),
        ("album", text(t.album.as_deref())),
        ("album_artist", text(t.album_artist.as_deref())),
        ("label", text(t.label.as_deref())),
        ("genre", text(t.genre.as_deref())),
        ("composer", text(t.composer.as_deref())),
        ("grouping", text(t.grouping.as_deref())),
        ("comment", text(t.comment.as_deref())),
        ("mix", text(t.mix.as_deref())),
        ("producer", text(t.producer.as_deref())),
        ("comment2", text(t.comment2.as_deref())),
        ("year", int(t.year.map(i64::from))),
        ("track_no", int(t.track_no.map(i64::from))),
        ("disc_no", int(t.disc_no.map(i64::from))),
        ("bpm", bpm),
        ("key_camelot", key_col(|k| k.camelot)),
        ("key_open", key_col(|k| k.open)),
        ("key_musical", key_col(|k| k.musical)),
        ("rating", int(t.rating.map(|r| i64::from(r.min(5))))),
        (
            "color",
            int(t.color.map(|c| i64::from(TrackColor::nearest(c).rgb()))),
        ),
        ("play_count", int(t.play_count.filter(|c| *c >= 0))),
        ("duration_ms", int(t.duration_ms.and_then(round_i64))),
        ("bitrate", int(t.bitrate.map(i64::from).filter(|v| *v > 0))),
        (
            "sample_rate",
            int(t.sample_rate.map(i64::from).filter(|v| *v > 0)),
        ),
        ("file_size", int(t.file_size.filter(|v| *v >= 0))),
    ]
}

fn is_empty_value(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Text(s) => s.is_empty(),
        Value::Integer(i) => *i == 0,
        Value::Real(r) => *r == 0.0,
        Value::Blob(_) => false,
    }
}

#[allow(clippy::struct_field_names)] // reason: names say which key each map is indexed by
struct Index {
    by_path: HashMap<String, i64>,
    by_name_size: HashMap<(String, i64), Vec<i64>>,
    by_link: HashMap<String, i64>,
}

fn file_name(path_lc: &str) -> String {
    path_lc.rsplit('/').next().unwrap_or(path_lc).to_owned()
}

/// `app` = `None` for a source without ids of its own (M3U, folder lists): no app links.
fn load_index(conn: &Connection, app: Option<DjApp>) -> Result<Index> {
    let mut by_path = HashMap::new();
    let mut by_name_size: HashMap<(String, i64), Vec<i64>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT id, path_lc, file_size FROM track")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let path_lc: String = r.get(1)?;
        let size: Option<i64> = r.get(2)?;
        if let Some(size) = size {
            by_name_size
                .entry((file_name(&path_lc), size))
                .or_default()
                .push(id);
        }
        by_path.insert(path_lc, id);
    }
    let mut by_link = HashMap::new();
    if let Some(app) = app {
        let mut stmt = conn.prepare(
            "SELECT external_id, track_id FROM app_link WHERE app = ?1 AND external_id IS NOT NULL",
        )?;
        let mut rows = stmt.query([app.key()])?;
        while let Some(r) = rows.next()? {
            by_link.insert(r.get::<_, String>(0)?, r.get::<_, i64>(1)?);
        }
    }
    Ok(Index {
        by_path,
        by_name_size,
        by_link,
    })
}

/// sync.md §3: app link, then path (ASCII-case-insensitive like `path_lc`), then name + size.
fn locate(idx: &Index, t: &SnapTrack, path: &str) -> Option<i64> {
    if let Some(id) = idx.by_link.get(&t.external_id) {
        return Some(*id);
    }
    let lc = path.to_ascii_lowercase();
    if let Some(id) = idx.by_path.get(&lc) {
        return Some(*id);
    }
    let size = t.file_size?;
    match idx.by_name_size.get(&(file_name(&lc), size))?.as_slice() {
        [only] => Some(*only),
        _ => None, // ambiguous: better a new track than a wrong match
    }
}

fn merge(
    tx: &Transaction<'_>,
    snap: &Snapshot,
    opts: &ImportOptions,
    now_ms: i64,
    cancelled: &dyn Fn() -> bool,
) -> Result<ImportReport> {
    // M3U and folder lists have no app of their own: matched by path only, no app link.
    let app = snap.app;
    let mut idx = load_index(tx, app)?;
    let mut report = ImportReport::default();
    let mut ids: HashMap<&str, i64> = HashMap::with_capacity(snap.tracks.len());

    for (n, t) in snap.tracks.iter().enumerate() {
        if n % CANCEL_EVERY == 0 && cancelled() {
            return Err(DbError::Cancelled);
        }
        let (path, streaming) = match (&t.path, &t.stream_uri) {
            (Some(p), _) if !p.trim().is_empty() => (norm_path(p), false),
            (_, Some(u)) if !u.trim().is_empty() => (format!("{STREAM_PREFIX}{}", u.trim()), true),
            _ => continue,
        };
        if streaming {
            report.streaming += 1;
        }
        let id = if let Some(id) = locate(&idx, t, &path) {
            report.matched += 1;
            if !opts.playlists_only {
                let mut changed = update_fields(tx, id, t, opts, now_ms)?;
                changed |= import_performance(tx, id, t, app, opts)?;
                report.updated += u32::from(changed);
            }
            id
        } else {
            let id = insert_track(tx, t, &path, streaming, now_ms)?;
            report.added += 1;
            let lc = path.to_ascii_lowercase();
            if let Some(size) = t.file_size {
                idx.by_name_size
                    .entry((file_name(&lc), size))
                    .or_default()
                    .push(id);
            }
            idx.by_path.insert(lc, id);
            if !opts.playlists_only {
                import_performance(tx, id, t, app, opts)?;
            }
            id
        };
        if let Some(app) = app {
            tx.prepare_cached(
                "INSERT INTO app_link (track_id, app, external_id) VALUES (?1, ?2, ?3)
                 ON CONFLICT(track_id, app) DO UPDATE SET external_id = excluded.external_id",
            )?
            .execute(params![id, app.key(), t.external_id])?;
            idx.by_link.insert(t.external_id.clone(), id);
        }
        ids.insert(t.external_id.as_str(), id);
    }

    import_playlists(tx, snap, opts, &ids, now_ms, &mut report, cancelled)?;
    Ok(report)
}

fn insert_track(
    tx: &Transaction<'_>,
    t: &SnapTrack,
    path: &str,
    streaming: bool,
    now_ms: i64,
) -> Result<i64> {
    let format = if streaming {
        "stream".to_owned()
    } else {
        path.rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .filter(|e| !e.is_empty() && e.len() <= 5 && !e.contains('/'))
            .unwrap_or_default()
    };
    let date_added = t.date_added_ms.filter(|d| *d > 0).unwrap_or(now_ms);
    let fields = fields(t);
    let cols: Vec<&str> = fields.iter().map(|f| f.0).collect();
    let marks: Vec<String> = (0..fields.len()).map(|i| format!("?{}", i + 5)).collect();
    let sql = format!(
        "INSERT INTO track (path, path_lc, date_added, date_modified, missing, format, {})
         VALUES (?1, lower(?1), ?2, ?3, 0, ?4, {})",
        cols.join(", "),
        marks.join(", ")
    );
    let mut args: Vec<Value> = vec![
        Value::Text(path.to_owned()),
        Value::Integer(date_added),
        Value::Integer(now_ms),
        if format.is_empty() {
            Value::Null
        } else {
            Value::Text(format)
        },
    ];
    // `play_count` is NOT NULL DEFAULT 0, which an explicit NULL would not trigger.
    args.extend(fields.into_iter().map(|(col, v)| match v {
        Value::Null if col == "play_count" => Value::Integer(0),
        v => v,
    }));
    tx.prepare_cached(&sql)?.execute(params_from_iter(args))?;
    Ok(tx.last_insert_rowid())
}

/// Fills (or overwrites) the tag fields of a matched track; true when anything changed.
fn update_fields(
    tx: &Transaction<'_>,
    id: i64,
    t: &SnapTrack,
    opts: &ImportOptions,
    now_ms: i64,
) -> Result<bool> {
    let new = fields(t);
    let cols: Vec<&str> = new.iter().map(|f| f.0).collect();
    let current: Vec<Value> = tx
        .prepare_cached(&format!(
            "SELECT {} FROM track WHERE id = ?1",
            cols.join(", ")
        ))?
        .query_row([id], |r| {
            (0..cols.len()).map(|i| r.get::<_, Value>(i)).collect()
        })?;
    let key_pos = cols.iter().position(|c| *c == "key_camelot").unwrap_or(0);
    let key_ok = !opts.fill_empty_only || current.get(key_pos).is_none_or(is_empty_value);
    let mut sets = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    let mut written: Vec<TrackField> = Vec::new();
    for ((col, value), old) in new.into_iter().zip(&current) {
        if matches!(value, Value::Null) || value == *old {
            continue;
        }
        // A locked field keeps its value (SAFE-08).
        let field = TrackField::from_column(col);
        if let Some(f) = field
            && is_locked(tx, id, f)?
        {
            continue;
        }
        let allowed = if col.starts_with("key_") {
            key_ok
        } else {
            !opts.fill_empty_only || is_empty_value(old)
        };
        if allowed {
            args.push(value);
            sets.push(format!("{col} = ?{}", args.len() + 2));
            written.extend(field);
        }
    }
    if sets.is_empty() {
        return Ok(false);
    }
    let sql = format!(
        "UPDATE track SET date_modified = ?2, {} WHERE id = ?1",
        sets.join(", ")
    );
    let mut all = vec![Value::Integer(id), Value::Integer(now_ms)];
    all.extend(args);
    tx.prepare_cached(&sql)?.execute(params_from_iter(all))?;
    for f in written {
        record_source(tx, id, f, FieldSource::Import, now_ms)?;
    }
    Ok(true)
}

fn cue_kind_sql(k: CueKind) -> &'static str {
    match k {
        CueKind::Hot => "hot",
        CueKind::Memory => "memory",
        CueKind::Loop => "loop",
        CueKind::FadeIn => "fade_in",
        CueKind::FadeOut => "fade_out",
        CueKind::Load => "load",
    }
}

fn cue_kind_from(s: &str) -> Option<CueKind> {
    Some(match s {
        "hot" => CueKind::Hot,
        "memory" => CueKind::Memory,
        "loop" => CueKind::Loop,
        "fade_in" => CueKind::FadeIn,
        "fade_out" => CueKind::FadeOut,
        "load" => CueKind::Load,
        _ => return None,
    })
}

fn has_rows(tx: &Connection, sql: &str, id: i64) -> Result<bool> {
    Ok(tx.prepare_cached(sql)?.exists([id])?)
}

/// SYNC-17: the app's cue times converted to ours, by OUR file's format and encoder. `None` when
/// the offset is zero (the common case), so nothing is cloned.
fn to_our_time_base(
    tx: &Transaction<'_>,
    id: i64,
    t: &SnapTrack,
    app: DjApp,
) -> Result<Option<SnapTrack>> {
    if t.cues.is_empty() && t.grid.is_empty() {
        return Ok(None);
    }
    let (kind, encoder): (Option<String>, Option<String>) = tx
        .prepare_cached("SELECT format, encoder FROM track WHERE id = ?1")?
        .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let Some(codec) = kind.as_deref() else {
        return Ok(None);
    };
    if cf_core::offsets::cue_offset_ms(app, codec, encoder.as_deref()) == 0.0 {
        return Ok(None);
    }
    let mut ours = t.clone();
    ours.kind = kind;
    ours.encoder = encoder;
    cf_core::offsets::shift_track(&mut ours, app, false);
    Ok(Some(ours))
}

/// Cues and beatgrid of a matched/new track. Hot and memory cues stay separate (sync.md §5).
/// True when something was written.
fn import_performance(
    tx: &Transaction<'_>,
    id: i64,
    t: &SnapTrack,
    app: Option<DjApp>,
    opts: &ImportOptions,
) -> Result<bool> {
    let shifted = match app {
        Some(app) => to_our_time_base(tx, id, t, app)?,
        None => None,
    };
    let t = shifted.as_ref().unwrap_or(t);
    let mut wrote = false;
    if opts.import_cues
        && !t.cues.is_empty()
        && !has_rows(tx, "SELECT 1 FROM cue WHERE track_id = ?1", id)?
    {
        let mut ins = tx.prepare_cached(
            "INSERT INTO cue (track_id, kind, slot, start_ms, end_ms, label, color)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for c in &t.cues {
            let slot = c.slot.filter(|s| *s <= 15);
            if c.kind == CueKind::Hot && slot.is_none() {
                continue;
            }
            if !c.start_ms.is_finite() || c.start_ms < 0.0 {
                continue;
            }
            let slot = matches!(c.kind, CueKind::Hot | CueKind::Loop)
                .then_some(slot)
                .flatten();
            ins.execute(params![
                id,
                cue_kind_sql(c.kind),
                slot,
                c.start_ms,
                c.end_ms.filter(|e| e.is_finite() && *e >= c.start_ms),
                text(c.label.as_deref()),
                c.color.map(i64::from),
            ])?;
            wrote = true;
        }
    }
    let has_grid = has_rows(tx, "SELECT 1 FROM beatgrid_marker WHERE track_id = ?1", id)?;
    if !t.grid.is_empty() && (!has_grid || !opts.keep_existing_grids) {
        if has_grid {
            tx.execute("DELETE FROM beatgrid_marker WHERE track_id = ?1", [id])?;
        }
        let mut ins = tx.prepare_cached(
            "INSERT OR IGNORE INTO beatgrid_marker (track_id, pos_ms, bpm, beat_in_bar)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for g in &t.grid {
            if g.pos_ms.is_finite() && g.bpm.is_finite() && g.bpm > 0.0 {
                ins.execute(params![id, g.pos_ms, g.bpm, g.beat_in_bar.clamp(1, 4)])?;
                wrote = true;
            }
        }
    }
    Ok(wrote)
}

// ------------------------------------------------------------ playlists

struct Lists<'a> {
    tx: &'a Transaction<'a>,
    ids: &'a HashMap<&'a str, i64>,
    now_ms: i64,
    total: i64,
    cancelled: &'a dyn Fn() -> bool,
    /// Filling one of the user's own lists (an earlier export coming back): add, never remove.
    own: bool,
}

fn import_playlists(
    tx: &Transaction<'_>,
    snap: &Snapshot,
    opts: &ImportOptions,
    ids: &HashMap<&str, i64>,
    now_ms: i64,
    report: &mut ImportReport,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    if snap.playlists.is_empty() {
        return Ok(());
    }
    let total: i64 = tx.query_row("SELECT count(*) FROM playlist", [], |r| r.get(0))?;
    let mut lists = Lists {
        tx,
        ids,
        now_ms,
        total,
        cancelled,
        own: false,
    };
    let top = lists.child(None, opts.folder_name.trim(), "folder")?.0;
    // Remember which folder holds this app's lists: exporting back to the same app unwraps it,
    // so the app's own crates/playlists match instead of coming back nested (and duplicated).
    if let Some(app) = snap.app {
        tx.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![import_folder_key(app), top.to_string()],
        )?;
    }
    // A top-level list we exported to this app earlier comes back into that same list, not as a
    // copy under the import folder (round trip without duplicates).
    let exported = match snap.app {
        Some(app) => exported_lists(tx, app)?,
        None => Vec::new(),
    };
    for node in &snap.playlists {
        let (name, kind) = match node {
            SnapNode::Folder { name, .. } => (name, "folder"),
            SnapNode::Playlist { name, .. } => (name, "playlist"),
        };
        let back = exported
            .iter()
            .find(|(_, n, k)| n == name.trim() && k == kind)
            .map(|(id, _, _)| *id)
            .filter(|id| *id != top);
        match back {
            Some(id) => {
                lists.own = true;
                let done = lists.fill(id, node, report);
                lists.own = false;
                done?;
            }
            None => lists.node(Some(top), node, report)?,
        }
    }
    Ok(())
}

/// `setting` key of the lists exported to `app` (ids that became top-level lists there).
fn exported_key(app: DjApp) -> String {
    format!("exported_lists.{}", app.key())
}

/// Live lists recorded by [`Db::note_export`] for `app`: `(id, name, kind)`.
fn exported_lists(conn: &Connection, app: DjApp) -> Result<Vec<(i64, String, String)>> {
    let ids: Vec<i64> = conn
        .query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [exported_key(app)],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let mut stmt = conn.prepare_cached(
        "SELECT name, kind FROM playlist WHERE id = ?1 AND deleted_at IS NULL
         AND kind IN ('folder', 'playlist')",
    )?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some((name, kind)) = stmt
            .query_row([id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .optional()?
        {
            out.push((id, name.trim().to_owned(), kind));
        }
    }
    Ok(out)
}

impl Lists<'_> {
    /// A live child of `parent` with this name and kind, created when missing. `.1` = created.
    fn child(&mut self, parent: Option<i64>, name: &str, kind: &str) -> Result<(i64, bool)> {
        let name = name.trim();
        let name = if name.is_empty() { "-" } else { name };
        let found: Option<i64> = self
            .tx
            .prepare_cached(
                "SELECT id FROM playlist WHERE parent_id IS ?1 AND name = ?2 AND kind = ?3
                 AND deleted_at IS NULL ORDER BY sort_index, id LIMIT 1",
            )?
            .query_row(params![parent, name, kind], |r| r.get(0))
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                other => Err(other),
            })?;
        if let Some(id) = found {
            return Ok((id, false));
        }
        if self.total >= MAX_LISTS {
            return invalid("too many lists");
        }
        self.total += 1;
        self.tx
            .prepare_cached(
                "INSERT INTO playlist (parent_id, name, kind, sort_index, created_at, updated_at)
                 VALUES (?1, ?2, ?3, (SELECT coalesce(max(sort_index), -1) + 1 FROM playlist
                                      WHERE parent_id IS ?1), ?4, ?4)",
            )?
            .execute(params![parent, name, kind, self.now_ms])?;
        Ok((self.tx.last_insert_rowid(), true))
    }

    fn node(
        &mut self,
        parent: Option<i64>,
        node: &SnapNode,
        report: &mut ImportReport,
    ) -> Result<()> {
        if (self.cancelled)() {
            return Err(DbError::Cancelled);
        }
        let (name, kind) = match node {
            SnapNode::Folder { name, .. } => (name, "folder"),
            SnapNode::Playlist { name, .. } => (name, "playlist"),
        };
        let (id, _) = self.child(parent, name, kind)?;
        self.fill(id, node, report)
    }

    /// Imports `node`'s content into the existing list `id` (children or entries).
    fn fill(&mut self, id: i64, node: &SnapNode, report: &mut ImportReport) -> Result<()> {
        if (self.cancelled)() {
            return Err(DbError::Cancelled);
        }
        match node {
            SnapNode::Folder { children, .. } => {
                for c in children {
                    self.node(Some(id), c, report)?;
                }
            }
            SnapNode::Playlist { name, entries } => {
                report.playlists += 1;
                let mut tracks = Vec::with_capacity(entries.len());
                for e in entries {
                    match self.ids.get(e.as_str()) {
                        Some(t) => tracks.push(*t),
                        None => report.orphans += 1,
                    }
                }
                if self.own {
                    return self.append(id, name, &tracks, report);
                }
                self.tx
                    .execute("DELETE FROM playlist_track WHERE playlist_id = ?1", [id])?;
                let mut ins = self.tx.prepare_cached(
                    "INSERT INTO playlist_track (playlist_id, track_id, position) VALUES (?1, ?2, ?3)",
                )?;
                for (pos, t) in tracks.iter().enumerate() {
                    ins.execute(params![id, t, i64::try_from(pos).unwrap_or(i64::MAX)])?;
                }
                self.tx.execute(
                    "UPDATE playlist SET updated_at = ?2 WHERE id = ?1",
                    params![id, self.now_ms],
                )?;
                report.entries += u32::try_from(tracks.len()).unwrap_or(u32::MAX);
            }
        }
        Ok(())
    }

    /// SAFE-01 for the user's own list: appends the tracks it doesn't have yet, in the app's
    /// order, and never removes one (tracks missing on the app side stay).
    fn append(
        &mut self,
        id: i64,
        name: &str,
        tracks: &[i64],
        report: &mut ImportReport,
    ) -> Result<()> {
        let mut have: std::collections::HashSet<i64> = {
            let mut stmt = self
                .tx
                .prepare_cached("SELECT track_id FROM playlist_track WHERE playlist_id = ?1")?;
            stmt.query_map([id], |r| r.get(0))?
                .collect::<std::result::Result<_, _>>()?
        };
        let mut pos: i64 = self.tx.query_row(
            "SELECT coalesce(max(position), -1) + 1 FROM playlist_track WHERE playlist_id = ?1",
            [id],
            |r| r.get(0),
        )?;
        let mut ins = self.tx.prepare_cached(
            "INSERT INTO playlist_track (playlist_id, track_id, position) VALUES (?1, ?2, ?3)",
        )?;
        let mut added = 0u32;
        for t in tracks {
            if have.insert(*t) {
                ins.execute(params![id, t, pos])?;
                pos += 1;
                added += 1;
            }
        }
        if added > 0 {
            self.tx.execute(
                "UPDATE playlist SET updated_at = ?2 WHERE id = ?1",
                params![id, self.now_ms],
            )?;
            report.entries += added;
            if report.lists_updated.len() < MAX_NAMED {
                report.lists_updated.push(name.trim().to_owned());
            }
        }
        Ok(())
    }
}

// --------------------------------------------------------------- export

/// `setting` key of the folder the last import from `app` went into.
fn import_folder_key(app: DjApp) -> String {
    format!("import_folder.{}", app.key())
}

/// The folder to unwrap when exporting to `target` (see [`import_playlists`]).
fn import_folder(conn: &Connection, target: Option<DjApp>) -> Result<Option<i64>> {
    let Some(app) = target else {
        return Ok(None);
    };
    let value: Option<String> = conn
        .query_row(
            "SELECT value FROM setting WHERE key = ?1",
            [import_folder_key(app)],
            |r| r.get(0),
        )
        .optional()?;
    Ok(value.and_then(|v| v.trim().parse().ok()))
}

struct ListRow {
    parent: Option<i64>,
    name: String,
    kind: String,
}

type Children = HashMap<Option<i64>, Vec<i64>>;

/// Live folders and static playlists, children in tree order.
fn list_tree(conn: &Connection) -> Result<(HashMap<i64, ListRow>, Children)> {
    let mut rows: HashMap<i64, ListRow> = HashMap::new();
    let mut children: Children = HashMap::new();
    let mut stmt = conn.prepare(
        "SELECT id, parent_id, name, kind FROM playlist
         WHERE deleted_at IS NULL AND kind IN ('folder', 'playlist')
         ORDER BY sort_index, id",
    )?;
    let mut r = stmt.query([])?;
    while let Some(row) = r.next()? {
        let id: i64 = row.get(0)?;
        let parent: Option<i64> = row.get(1)?;
        children.entry(parent).or_default().push(id);
        rows.insert(
            id,
            ListRow {
                parent,
                name: row.get(2)?,
                kind: row.get(3)?,
            },
        );
    }
    Ok((rows, children))
}

/// Records which of our lists became top-level lists in `app` after an export, so the next
/// import from `app` brings them back into the same lists (see [`import_playlists`]). Lists
/// under the import folder are left out: they go back there anyway.
fn note_export(tx: &Transaction<'_>, app: DjApp, lists: Option<&[i64]>) -> Result<()> {
    let (rows, children) = list_tree(tx)?;
    let unwrap = import_folder(tx, Some(app))?;
    let mut ids: Vec<i64> = exported_lists(tx, app)?
        .into_iter()
        .map(|(id, ..)| id)
        .collect();
    for id in select_roots(&rows, &children, lists) {
        let parent = rows.get(&id).and_then(|r| r.parent);
        if Some(id) != unwrap && (unwrap.is_none() || parent != unwrap) && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let keep = ids
        .len()
        .saturating_sub(usize::try_from(MAX_LISTS).unwrap_or(usize::MAX));
    let json = serde_json::to_string(&ids[keep..]).map_err(|_| DbError::Invalid("lists"))?;
    tx.execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![exported_key(app), json],
    )?;
    Ok(())
}

fn export(conn: &Connection, lists: Option<&[i64]>, target: Option<DjApp>) -> Result<Snapshot> {
    let (rows, children) = list_tree(conn)?;
    let roots = select_roots(&rows, &children, lists);
    export_from(conn, &rows, &children, roots, lists, target)
}

/// The lists an export starts from: all top-level lists, or the selected ones without those
/// already inside another selected folder.
fn select_roots(
    rows: &HashMap<i64, ListRow>,
    children: &Children,
    lists: Option<&[i64]>,
) -> Vec<i64> {
    match lists {
        None => children.get(&None).cloned().unwrap_or_default(),
        Some(sel) => {
            let has_selected_ancestor = |mut id: i64| {
                let mut hops = 0;
                while let Some(p) = rows.get(&id).and_then(|r| r.parent) {
                    if sel.contains(&p) {
                        return true;
                    }
                    id = p;
                    hops += 1;
                    if hops > 10_000 {
                        break;
                    }
                }
                false
            };
            let mut seen = Vec::new();
            for id in sel {
                if rows.contains_key(id) && !seen.contains(id) && !has_selected_ancestor(*id) {
                    seen.push(*id);
                }
            }
            seen
        }
    }
}

fn export_from(
    conn: &Connection,
    rows: &HashMap<i64, ListRow>,
    children: &Children,
    roots: Vec<i64>,
    lists: Option<&[i64]>,
    target: Option<DjApp>,
) -> Result<Snapshot> {
    let archived: std::collections::HashSet<i64> = {
        let mut stmt = conn.prepare("SELECT id FROM track WHERE date_archived IS NOT NULL")?;
        stmt.query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    let mut wanted: Vec<i64> = Vec::new();
    let mut seen_tracks = std::collections::HashSet::new();
    let mut entries_stmt = conn
        .prepare("SELECT track_id FROM playlist_track WHERE playlist_id = ?1 ORDER BY position")?;
    let tree = Tree {
        rows,
        children,
        unwrap: import_folder(conn, target)?,
    };
    let mut playlists = Vec::with_capacity(roots.len());
    let mut entries = |pl: i64| -> Result<Vec<String>> {
        let ids = entries_stmt
            .query_map([pl], |r| r.get::<_, i64>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let mut list = Vec::with_capacity(ids.len());
        for t in ids.into_iter().filter(|t| !archived.contains(t)) {
            if seen_tracks.insert(t) {
                wanted.push(t);
            }
            list.push(t.to_string());
        }
        Ok(list)
    };
    for id in roots {
        build_node(id, 1, &tree, &mut entries, &mut playlists)?;
    }

    if lists.is_none() {
        let mut stmt =
            conn.prepare("SELECT id FROM track WHERE date_archived IS NULL ORDER BY id")?;
        wanted = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
    }
    let mut tracks = load_tracks(conn, &wanted)?;
    if let Some(app) = target {
        fill_links(conn, &mut tracks, app)?;
    }
    Ok(Snapshot {
        app: None,
        version: None,
        tracks,
        playlists,
    })
}

/// The tree under `id` for export, pushed onto `out`. The `unwrap` folder (where the target app's
/// own lists were imported) is replaced by its children, so they land where the app keeps them.
fn build_node(
    id: i64,
    depth: usize,
    tree: &Tree<'_>,
    entries: &mut dyn FnMut(i64) -> Result<Vec<String>>,
    out: &mut Vec<SnapNode>,
) -> Result<()> {
    let row = tree
        .rows
        .get(&id)
        .ok_or(DbError::Invalid("list not found"))?;
    if row.kind != "folder" {
        out.push(SnapNode::Playlist {
            name: row.name.clone(),
            entries: entries(id)?,
        });
        return Ok(());
    }
    if depth > limits::MAX_DEPTH {
        return invalid("playlists nested too deeply");
    }
    let mut kids = Vec::new();
    for c in tree.children.get(&Some(id)).into_iter().flatten() {
        build_node(*c, depth + 1, tree, entries, &mut kids)?;
    }
    if tree.unwrap == Some(id) {
        out.extend(kids);
    } else {
        out.push(SnapNode::Folder {
            name: row.name.clone(),
            children: kids,
        });
    }
    Ok(())
}

struct Tree<'a> {
    rows: &'a HashMap<i64, ListRow>,
    children: &'a HashMap<Option<i64>, Vec<i64>>,
    unwrap: Option<i64>,
}

/// SAFE-12: the app's id for each track from a previous sync (`external_id` = our track id).
fn fill_links(conn: &Connection, tracks: &mut [SnapTrack], app: DjApp) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "SELECT external_id FROM app_link WHERE track_id = ?1 AND app = ?2
         AND external_id IS NOT NULL",
    )?;
    for t in tracks {
        let Ok(id) = t.external_id.parse::<i64>() else {
            continue;
        };
        t.link_id = stmt
            .query_row(params![id, app.key()], |r| r.get(0))
            .optional()?;
    }
    Ok(())
}

// reason: `..Default::default()` keeps a field added to SnapTrack later from breaking this build.
#[allow(clippy::needless_update)]
fn load_tracks(conn: &Connection, ids: &[i64]) -> Result<Vec<SnapTrack>> {
    let mut track = conn.prepare(
        "SELECT path, title, artist, remixer, album, album_artist, label, genre, composer,
                grouping, comment, year, track_no, disc_no, bpm, key_camelot, key_musical, rating,
                color, play_count, date_added, duration_ms, bitrate, sample_rate, file_size, format, encoder,
                mix, producer, comment2
         FROM track WHERE id = ?1",
    )?;
    let mut cues = conn.prepare(
        "SELECT kind, slot, start_ms, end_ms, label, color FROM cue WHERE track_id = ?1
         ORDER BY start_ms, id",
    )?;
    let mut grid = conn.prepare(
        "SELECT pos_ms, bpm, beat_in_bar FROM beatgrid_marker WHERE track_id = ?1 ORDER BY pos_ms",
    )?;
    let mut out = Vec::with_capacity(ids.len());
    for &id in ids {
        let found = track.query_row([id], |r| {
            let path: String = r.get(0)?;
            let (path, stream_uri) = match path.strip_prefix(STREAM_PREFIX) {
                Some(uri) => (None, Some(uri.to_owned())),
                None => (Some(path), None),
            };
            let key_musical: Option<String> = r.get(16)?;
            let key_camelot: Option<String> = r.get(15)?;
            let color: Option<i64> = r.get(18)?;
            Ok(SnapTrack {
                external_id: id.to_string(),
                link_id: None,
                path,
                stream_uri,
                title: r.get(1)?,
                artist: r.get(2)?,
                remixer: r.get(3)?,
                album: r.get(4)?,
                album_artist: r.get(5)?,
                label: r.get(6)?,
                genre: r.get(7)?,
                composer: r.get(8)?,
                grouping: r.get(9)?,
                comment: r.get(10)?,
                mix: r.get(27)?,
                producer: r.get(28)?,
                comment2: r.get(29)?,
                year: r.get(11)?,
                track_no: r.get(12)?,
                disc_no: r.get(13)?,
                bpm: r.get(14)?,
                key: key_musical.or(key_camelot),
                rating: r
                    .get::<_, Option<i64>>(17)?
                    .and_then(|v| u8::try_from(v).ok()),
                color: color.and_then(|c| u32::try_from(c).ok()),
                play_count: r.get(19)?,
                date_added_ms: r.get(20)?,
                duration_ms: r.get::<_, Option<i64>>(21)?.map(|v| v as f64),
                bitrate: r.get(22)?,
                sample_rate: r.get(23)?,
                file_size: r.get(24)?,
                kind: r.get(25)?,
                encoder: r.get(26)?,
                cues: Vec::new(),
                grid: Vec::new(),
                ..Default::default()
            })
        });
        let mut t = match found {
            Ok(t) => t,
            Err(rusqlite::Error::QueryReturnedNoRows) => continue,
            Err(e) => return Err(e.into()),
        };
        t.cues = cues
            .query_map([id], |r| {
                let kind: String = r.get(0)?;
                let slot: Option<i64> = r.get(1)?;
                let color: Option<i64> = r.get(5)?;
                Ok(cue_kind_from(&kind).map(|kind| SnapCue {
                    kind,
                    slot: slot.and_then(|s| u8::try_from(s).ok()),
                    start_ms: r.get(2).unwrap_or(0.0),
                    end_ms: r.get(3).unwrap_or(None),
                    label: r.get(4).unwrap_or(None),
                    color: color.and_then(|c| u32::try_from(c).ok()),
                }))
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();
        t.grid = grid
            .query_map([id], |r| {
                Ok(GridMarker {
                    pos_ms: r.get(0)?,
                    bpm: r.get(1)?,
                    beat_in_bar: u8::try_from(r.get::<_, i64>(2)?).unwrap_or(1),
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        out.push(t);
    }
    Ok(out)
}

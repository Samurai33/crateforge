# Architecture

## 1. Overview
```
┌──────────── React UI (src/) ────────────┐
│ TanStack Query ⇄ generated bindings.ts  │  Zustand (UI state)
└──────────────┬──────────────────────────┘
        Tauri IPC (commands + events, tauri-specta typed)
┌──────────────┴──────────────────────────┐
│ src-tauri: AppState { db_pool, jobs, settings }        │
└──┬──────┬──────┬──────┬──────┬──────┬───────┬────────┘
 cf-db  cf-scan cf-tags cf-audio cf-dedupe cf-formats cf-online
   └───────── all depend on cf-core (types) ─┘   cf-jobs orchestrates
```
Rule: crates never depend on Tauri. `src-tauri` is the only place that knows about IPC.

## 2. Data storage
- App data dir: `<OS app data>/CrateForge/`
  - `library.db` (SQLite, WAL, `synchronous=NORMAL`, `mmap_size=256MB`, `cache_size=-64000`)
  - `cache/waveforms/<track_id>.bin` (zstd), `cache/art/<sha>.jpg` (thumbnails 64/256 px)
  - `backups/` rolling zips of library.db + target DJ DB before sync
- Connections (`crates/cf-db`): 1 writer behind a mutex (every write is a transaction via `Db::write`) + a small pool of
  read-only connections (`query_only`). No `r2d2_sqlite`/`refinery`: both pin their own `rusqlite`, and two bundled
  SQLite builds cannot link into one binary (`links = "sqlite3"`).

### 2.1 Schema (v1; forward-only migrations `crates/cf-db/migrations/NNNN_*.sql`, tracked by `PRAGMA user_version`)

> NOTE (E03): the shipped schema is `crates/cf-db/migrations/0001_init.sql` — source of truth over this sketch. It adds
> `edit_batch` (undo labels/state), `playlist.deleted_at`, FTS5 sync triggers, FK indexes and CHECK constraints.
```sql
CREATE TABLE track (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,         -- NFC normalized absolute path
  path_lc TEXT NOT NULL,             -- lowercase for case-insensitive FS matching
  file_size INTEGER, file_mtime INTEGER, file_hash BLOB,      -- xxh3-128 full
  hash_partial BLOB,                 -- 3x1MiB samples (start/middle/end), see duplicates.md
  fingerprint BLOB,                  -- chromaprint raw u32[] (first 120 s)
  format TEXT, codec TEXT, bitrate INTEGER, sample_rate INTEGER, bit_depth INTEGER,
  channels INTEGER, duration_ms INTEGER,
  title TEXT, artist TEXT, remixer TEXT, album TEXT, album_artist TEXT, label TEXT,
  genre TEXT, composer TEXT, grouping TEXT, comment TEXT, lyrics TEXT,
  year INTEGER, release_date TEXT, track_no INTEGER, disc_no INTEGER, isrc TEXT, catalog_no TEXT,
  bpm REAL, key_camelot TEXT, key_open TEXT, key_musical TEXT, energy INTEGER,
  rating INTEGER,                    -- 0..5
  color INTEGER,                     -- palette index 0..8 (see sync.md color map)
  play_count INTEGER DEFAULT 0, last_played INTEGER,
  date_added INTEGER NOT NULL, date_modified INTEGER NOT NULL,
  art_sha TEXT,
  analyzed_at INTEGER, analysis_ver INTEGER,
  missing INTEGER DEFAULT 0,         -- file not found at last check
  incoming INTEGER DEFAULT 0,
  extra JSON                         -- unknown/app-specific fields round-tripped
);
CREATE INDEX track_hash ON track(file_size, hash_partial);
CREATE INDEX track_artist_title ON track(artist, title);
CREATE VIRTUAL TABLE track_fts USING fts5(title, artist, remixer, album, label, genre, comment,
  content='track', content_rowid='id', tokenize='unicode61 remove_diacritics 2');
-- triggers keep track_fts in sync (insert/update/delete)

CREATE TABLE cue (
  id INTEGER PRIMARY KEY, track_id INTEGER NOT NULL REFERENCES track ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK(kind IN ('hot','memory','loop','fade_in','fade_out','load')),
  slot INTEGER,                      -- 0..15 for hot cues, NULL for memory
  start_ms REAL NOT NULL, end_ms REAL, -- end for loops
  label TEXT, color INTEGER, locked INTEGER DEFAULT 0
);
CREATE TABLE beatgrid_marker (       -- multi-segment grids
  track_id INTEGER REFERENCES track ON DELETE CASCADE, pos_ms REAL, bpm REAL, beat_in_bar INTEGER,
  PRIMARY KEY(track_id, pos_ms)
);
CREATE TABLE playlist (
  id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES playlist, name TEXT NOT NULL,
  kind TEXT CHECK(kind IN ('folder','playlist','smart')), sort_index INTEGER,
  smart_rules JSON, created_at INTEGER, updated_at INTEGER
);
CREATE TABLE playlist_track (
  playlist_id INTEGER REFERENCES playlist ON DELETE CASCADE,
  track_id INTEGER REFERENCES track ON DELETE CASCADE, position INTEGER,
  PRIMARY KEY(playlist_id, position)
);
CREATE TABLE tag_category (id INTEGER PRIMARY KEY, name TEXT UNIQUE, color INTEGER, sort_index INTEGER);
CREATE TABLE tag (id INTEGER PRIMARY KEY, category_id INTEGER REFERENCES tag_category, name TEXT, sort_index INTEGER, UNIQUE(category_id,name));
CREATE TABLE track_tag (track_id INTEGER REFERENCES track ON DELETE CASCADE, tag_id INTEGER REFERENCES tag ON DELETE CASCADE, PRIMARY KEY(track_id, tag_id));
CREATE TABLE history_session (id INTEGER PRIMARY KEY, source_app TEXT, started_at INTEGER, ended_at INTEGER, location TEXT, rating INTEGER, notes TEXT);
CREATE TABLE history_entry (session_id INTEGER REFERENCES history_session ON DELETE CASCADE, track_id INTEGER REFERENCES track, played_at INTEGER, position INTEGER);
CREATE TABLE app_link (                -- identity of our track inside each DJ app
  track_id INTEGER REFERENCES track ON DELETE CASCADE, app TEXT, external_id TEXT,
  last_synced_hash BLOB, PRIMARY KEY(track_id, app)
);
CREATE TABLE edit_log (                -- undo/redo
  id INTEGER PRIMARY KEY, batch_id INTEGER, at INTEGER, entity TEXT, entity_id INTEGER,
  field TEXT, old JSON, new JSON
);
CREATE TABLE file_ops_log (id INTEGER PRIMARY KEY, batch_id INTEGER, at INTEGER, op TEXT, src TEXT, dst TEXT, undone INTEGER DEFAULT 0);
CREATE TABLE watch_folder (id INTEGER PRIMARY KEY, path TEXT UNIQUE, recursive INTEGER, auto_recipe_id INTEGER);
CREATE TABLE recipe (id INTEGER PRIMARY KEY, name TEXT, steps JSON);
CREATE TABLE dupe_ignore (a_hash BLOB, b_hash BLOB, PRIMARY KEY(a_hash,b_hash)); -- ordered pair of path hashes
CREATE TABLE setting (key TEXT PRIMARY KEY, value JSON);
```

## 3. IPC contract
- Commands: `#[tauri::command] #[specta::specta] async fn library_list_tracks(q: TrackQuery) -> Result<Page<TrackRow>, ApiError>`
- `pnpm gen:bindings` exports `src/bindings.ts`. UI imports only from there.
- Big lists: **never send 100k rows**. `library_list_tracks` takes `{filter, sort, offset, limit}`; UI table
  asks for windows of 200 rows as user scrolls (TanStack Virtual + Query infinite). Total count returned separately.
- `ApiError { code: string, message: string, detail?: string }` — codes enumerated in `cf-core::error`.
- Events (backend → UI): `job://progress {job_id, kind, done, total, message}`, `job://done`, `library://changed {track_ids[] | "all"}`, `watch://incoming {count}`.

## 4. Jobs (`cf-jobs`)
- `JobManager` (`crates/cf-jobs`) runs each job on its own OS thread (jobs are blocking IO/CPU work), cancellation via
  `JobCtx::checkpoint()`, progress throttled to 10 Hz, updates emitted as the typed event `job-updated` (`JobUpdated`).
- Kinds: `import`, `scan_folder`, `analyze`, `find_dupes`, `smart_fix`, `sync_<app>`, `lookup_tags`, `file_ops`, `backup`.
- Mutating jobs take a global `write_lock` (one at a time); read jobs run concurrently.
- Every mutating job: auto-backup (SYS-01, `BeforeWrite` hook; **a failed backup fails the job before it writes**) → run →
  write `edit_log`/`file_ops_log` with one `batch_id` (`cf_db::history::Batch`) → emit `library://changed`.
- Undo/redo: `Db::undo`/`redo` replay a batch's old/new values; a new batch discards the redo stack. Columns come only
  from the closed `TrackField` enum. Replay **aborts with `conflict`** if a field no longer holds the value the batch
  left (changed since by a rescan/import/sync) or the track is gone — never overwrites silently. Batches with
  `file_ops_log` rows are not undoable until FILE-04. Undo/redo run under the global write lock
  (`JobManager::try_exclusive`) and answer `busy` while a write job runs; a batch that was undone refuses more writes.
- Jobs: a panicking hook/body ends the job as `failed` (`catch_unwind`); the writer connection survives a poisoned mutex
  (its transaction rolled back on drop).
- Auto-backups live in `backups/auto/`, named `<ms>-job<id>.db`; pruning only touches that pattern and never the
  backup just written. Migrations of an existing library first write `<db>.pre-v<N>.bak`.
- Foreign keys: data the user would miss (playlist membership, play history, file-op records, playlist subtrees) is
  **not** cascade-deleted — deleting the parent fails until it is transferred (DD-04) or removed explicitly. Data
  derived from a track (cues, grid, tags, app links) cascades.
- Never nest `Db::read`/`Db::write` inside each other (small pool, non-reentrant writer).

## 5. Performance patterns
- Import: `jwalk` parallel walk → filter by extension → rayon `par_chunks(256)` read tags (lofty, no audio decode) → bounded channel → single writer inserting 1k rows/transaction.
- Skip unchanged: (path, size, mtime) equal ⇒ no re-read.
- Analysis decodes once, shares PCM (mono f32 @ 22.05 kHz via rubato) across waveform/BPM/key/energy/cues/fingerprint.
- Search: FTS5 prefix query (`term*`) + SQL filters; results capped and paginated.
> NOTE (E12 gate): `track_fts` has `prefix='1 2 3'` (V9). A broad free-text match (>= 1 in 10 tracks) runs the FTS
> query once per page into an id bitset and filters with the DIRECTONLY scalar `cf_id_in(?, t.id)`, so the count walks
> `track_live_duration` and the window walks the sort index; narrow matches keep `IN (FTS)`.
> NOTE (E12 gate): multi-column sorts (and a sorted playlist's ties) no longer sort the whole list: `narrowed` walks
> the primary column's sort index (index only) to the window's first/last primary key, counts the rows before that
> group by index ranges, and sorts only the groups inside the window (`crates/cf-db/src/library.rs`). Applies to the
> live library and to id-set scopes (`t.date_archived IS NULL AND cf_id_in(?, t.id)`).
> NOTE (E12 gate): a structured library search whose conditions read only `track_live_filter` columns (V10: bpm, key,
> year, rating, energy, genre, format, bitrate, duration, color, analyzed_at, artist, label) is evaluated once per page
> over that covering index into an exact id bitset (count + duration on the way); uncorrelated `t.id IN (SELECT …)`
> terms (tags, checks, free text) are pre-evaluated into the same bitset first. The default order is read from the
> bitset, other sorts walk their index probing it. Other fields (path, title:, comment:…) keep the plain query.
> NOTE (E12 gate): a sorted playlist without repeated tracks and without search terms becomes an id set read from
> `playlist_track_list_track (playlist_id, track_id)` (V10, index only); positions are looked up for the 200 shown rows.
> Playlists with repeats, folders and smartlists keep the plain query.
- UI: memoized row renderers, column virtualization when >20 columns visible, no re-render on progress events (subscribe in leaf components).

## 6. Supported audio formats
Read: MP3, AAC/M4A, ALAC, FLAC, WAV, AIFF, OGG Vorbis, Opus, WMA (tags only, no decode). Write tags: all except WMA.

## 7. Platform
macOS 11+ (universal), Windows 10 1809+ x64/arm64, Linux (WebKitGTK 4.1; Mixxx target). See ADR-0001.
Detect running DJ apps via `sysinfo` process names (see formats doc for names).

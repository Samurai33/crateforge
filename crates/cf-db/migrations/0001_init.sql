-- Schema V1 (ARCHITECTURE.md §2.1). Applied once; PRAGMA user_version tracks the version.
-- JSON columns are TEXT holding JSON. Times are UTC epoch milliseconds.
-- Foreign keys: data the user would miss (playlist membership, play history, file-op records,
-- playlist subtrees) is NOT cascade-deleted; deleting its parent fails until the data is
-- transferred or removed explicitly. Data derived from a track (cues, grid, tags, app links)
-- cascades with it.

CREATE TABLE track (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,              -- NFC-normalized absolute path
  path_lc TEXT NOT NULL,                  -- lowercase, for case-insensitive filesystems
  file_size INTEGER,
  file_mtime INTEGER,
  file_hash BLOB,                         -- xxh3-128 of the whole file
  hash_partial BLOB,                      -- xxh3-128 of 3×1 MiB samples (duplicates.md §3)
  fingerprint BLOB,                       -- chromaprint u32[] of the first 120 s
  format TEXT, codec TEXT, bitrate INTEGER, sample_rate INTEGER, bit_depth INTEGER,
  channels INTEGER, duration_ms INTEGER,
  title TEXT, artist TEXT, remixer TEXT, album TEXT, album_artist TEXT, label TEXT,
  genre TEXT, composer TEXT, grouping TEXT, comment TEXT, lyrics TEXT,
  year INTEGER, release_date TEXT, track_no INTEGER, disc_no INTEGER, isrc TEXT, catalog_no TEXT,
  bpm REAL, key_camelot TEXT, key_open TEXT, key_musical TEXT, energy INTEGER,
  rating INTEGER CHECK (rating BETWEEN 0 AND 5),
  color INTEGER,
  play_count INTEGER NOT NULL DEFAULT 0,
  last_played INTEGER,
  date_added INTEGER NOT NULL,
  date_modified INTEGER NOT NULL,
  art_sha TEXT,
  analyzed_at INTEGER, analysis_ver INTEGER,
  missing INTEGER NOT NULL DEFAULT 0,
  incoming INTEGER NOT NULL DEFAULT 0,
  extra TEXT                              -- JSON: unknown/app-specific fields round-tripped
);
CREATE INDEX track_size_partial ON track(file_size, hash_partial);
CREATE INDEX track_artist_title ON track(artist, title);
CREATE INDEX track_path_lc ON track(path_lc);
CREATE INDEX track_flags ON track(missing, incoming);

CREATE VIRTUAL TABLE track_fts USING fts5(
  title, artist, remixer, album, label, genre, comment,
  content = 'track', content_rowid = 'id',
  tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER track_fts_ai AFTER INSERT ON track BEGIN
  INSERT INTO track_fts(rowid, title, artist, remixer, album, label, genre, comment)
  VALUES (new.id, new.title, new.artist, new.remixer, new.album, new.label, new.genre, new.comment);
END;
CREATE TRIGGER track_fts_ad AFTER DELETE ON track BEGIN
  INSERT INTO track_fts(track_fts, rowid, title, artist, remixer, album, label, genre, comment)
  VALUES ('delete', old.id, old.title, old.artist, old.remixer, old.album, old.label, old.genre, old.comment);
END;
CREATE TRIGGER track_fts_au AFTER UPDATE OF title, artist, remixer, album, label, genre, comment ON track BEGIN
  INSERT INTO track_fts(track_fts, rowid, title, artist, remixer, album, label, genre, comment)
  VALUES ('delete', old.id, old.title, old.artist, old.remixer, old.album, old.label, old.genre, old.comment);
  INSERT INTO track_fts(rowid, title, artist, remixer, album, label, genre, comment)
  VALUES (new.id, new.title, new.artist, new.remixer, new.album, new.label, new.genre, new.comment);
END;

CREATE TABLE cue (
  id INTEGER PRIMARY KEY,
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('hot', 'memory', 'loop', 'fade_in', 'fade_out', 'load')),
  slot INTEGER CHECK (slot IS NULL OR slot BETWEEN 0 AND 15),
  start_ms REAL NOT NULL,
  end_ms REAL,
  label TEXT,
  color INTEGER,
  locked INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX cue_track ON cue(track_id);

CREATE TABLE beatgrid_marker (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  pos_ms REAL NOT NULL,
  bpm REAL NOT NULL,
  beat_in_bar INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (track_id, pos_ms)
);

CREATE TABLE playlist (
  id INTEGER PRIMARY KEY,
  parent_id INTEGER REFERENCES playlist(id),                 -- no cascade: "Recently deleted" uses deleted_at
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('folder', 'playlist', 'smart')),
  sort_index INTEGER NOT NULL DEFAULT 0,
  smart_rules TEXT,                       -- JSON (playlists.md)
  deleted_at INTEGER,                     -- "Recently deleted" (PL-01)
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX playlist_parent ON playlist(parent_id, sort_index);

CREATE TABLE playlist_track (
  playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
  track_id INTEGER NOT NULL REFERENCES track(id),  -- no cascade: membership must be transferred (DD-04) or removed explicitly
  position INTEGER NOT NULL,
  PRIMARY KEY (playlist_id, position)
);
CREATE INDEX playlist_track_track ON playlist_track(track_id);

CREATE TABLE tag_category (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  color INTEGER,
  sort_index INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE tag (
  id INTEGER PRIMARY KEY,
  category_id INTEGER NOT NULL REFERENCES tag_category(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  sort_index INTEGER NOT NULL DEFAULT 0,
  UNIQUE (category_id, name)
);
CREATE TABLE track_tag (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  tag_id INTEGER NOT NULL REFERENCES tag(id) ON DELETE CASCADE,
  PRIMARY KEY (track_id, tag_id)
);
CREATE INDEX track_tag_tag ON track_tag(tag_id);

CREATE TABLE history_session (
  id INTEGER PRIMARY KEY,
  source_app TEXT NOT NULL,
  started_at INTEGER NOT NULL,
  ended_at INTEGER,
  location TEXT,
  rating INTEGER,
  notes TEXT,
  UNIQUE (source_app, started_at)
);
CREATE TABLE history_entry (
  session_id INTEGER NOT NULL REFERENCES history_session(id) ON DELETE CASCADE,
  track_id INTEGER NOT NULL REFERENCES track(id),  -- no cascade: play history must be transferred, never lost
  played_at INTEGER NOT NULL,
  position INTEGER NOT NULL,
  PRIMARY KEY (session_id, position)
);
CREATE INDEX history_entry_track ON history_entry(track_id);

CREATE TABLE app_link (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  app TEXT NOT NULL,
  external_id TEXT,
  last_synced_hash BLOB,
  PRIMARY KEY (track_id, app)
);

-- Undo/redo (LIB-12). One batch per user action or mutating job.
CREATE TABLE edit_batch (
  id INTEGER PRIMARY KEY,
  label TEXT NOT NULL,                    -- i18n key + JSON args, rendered by the UI
  at INTEGER NOT NULL,
  undone INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE edit_log (
  id INTEGER PRIMARY KEY,
  batch_id INTEGER NOT NULL REFERENCES edit_batch(id) ON DELETE CASCADE,
  entity TEXT NOT NULL,                   -- 'track' (more entities as epics need them)
  entity_id INTEGER NOT NULL,
  field TEXT NOT NULL,                    -- whitelisted column name (cf_db::history::TrackField)
  old TEXT,                               -- JSON value
  new TEXT                                -- JSON value
);
CREATE INDEX edit_log_batch ON edit_log(batch_id);

CREATE TABLE file_ops_log (
  id INTEGER PRIMARY KEY,
  batch_id INTEGER NOT NULL REFERENCES edit_batch(id),  -- no cascade: the only record of moved files
  at INTEGER NOT NULL,
  op TEXT NOT NULL,
  src TEXT NOT NULL,
  dst TEXT,
  undone INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE watch_folder (
  id INTEGER PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  recursive INTEGER NOT NULL DEFAULT 1,
  auto_recipe_id INTEGER
);
CREATE TABLE recipe (id INTEGER PRIMARY KEY, name TEXT NOT NULL, steps TEXT NOT NULL);
CREATE TABLE dupe_ignore (a_hash BLOB NOT NULL, b_hash BLOB NOT NULL, PRIMARY KEY (a_hash, b_hash));
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);

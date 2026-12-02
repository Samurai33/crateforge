-- Schema V7: library depth (E25).

-- LIB-17 extra fields. Text fields are free text like `comment`; the three scores use the same
-- 1..=10 scale as `energy` (NULL = unknown). `date_archived` already exists (V5).
ALTER TABLE track ADD COLUMN mix TEXT;
ALTER TABLE track ADD COLUMN producer TEXT;
ALTER TABLE track ADD COLUMN lyricist TEXT;
ALTER TABLE track ADD COLUMN publisher TEXT;
ALTER TABLE track ADD COLUMN comment2 TEXT;
ALTER TABLE track ADD COLUMN extra1 TEXT;
ALTER TABLE track ADD COLUMN extra2 TEXT;
ALTER TABLE track ADD COLUMN danceability INTEGER CHECK (danceability BETWEEN 1 AND 10);
ALTER TABLE track ADD COLUMN popularity INTEGER CHECK (popularity BETWEEN 1 AND 10);
ALTER TABLE track ADD COLUMN happiness INTEGER CHECK (happiness BETWEEN 1 AND 10);

-- SAFE-08 field provenance + locks. One row per (track, field) that was written by a known
-- source or locked; no row = unknown source, unlocked. `field` = the `track` column name
-- (closed set: `cf_db::history::TrackField::column`). A locked field is changed only by a direct
-- single-field edit of the user (inspector / in-cell edit) and by undo/redo; every other writer
-- (rescan, DJ-app import, fixes, cleanups, recipes, bulk edit, find & replace, reload tags,
-- duplicate merge, analysis, lookups) skips it and reports the skip.
CREATE TABLE field_meta (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  field TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT 'unknown'
    CHECK (source IN ('unknown', 'user', 'file', 'import', 'fix', 'analyzer', 'mik', 'lookup')),
  locked INTEGER NOT NULL DEFAULT 0 CHECK (locked IN (0, 1)),
  at INTEGER NOT NULL,
  PRIMARY KEY (track_id, field)
) WITHOUT ROWID;
CREATE INDEX field_meta_locked ON field_meta(field) WHERE locked = 1;

-- LIB-20 broken-file scan: the last decode check of each track. `status`: 'ok' | 'corrupt'
-- (decoder errors) | 'truncated' (decoded length well short of the header's) | 'unreadable'
-- (can't open / no audio track) | 'timeout' (over the per-file budget). `detail` is a short
-- machine code (never a raw OS error or a path), `checked_size`/`checked_mtime` let a rescan skip
-- unchanged files.
CREATE TABLE track_check (
  track_id INTEGER PRIMARY KEY REFERENCES track(id) ON DELETE CASCADE,
  status TEXT NOT NULL CHECK (status IN ('ok', 'corrupt', 'truncated', 'unreadable', 'timeout')),
  detail TEXT,
  decoded_ms INTEGER,
  checked_size INTEGER,
  checked_mtime INTEGER,
  at INTEGER NOT NULL
);
CREATE INDEX track_check_bad ON track_check(status) WHERE status != 'ok';

-- Free-text search also covers the Mix field (LIB-17): rebuild the FTS index with it.
DROP TRIGGER track_fts_ai;
DROP TRIGGER track_fts_ad;
DROP TRIGGER track_fts_au;
DROP TABLE track_fts;
CREATE VIRTUAL TABLE track_fts USING fts5(
  title, artist, remixer, album, label, genre, comment, mix,
  content = 'track', content_rowid = 'id',
  tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER track_fts_ai AFTER INSERT ON track BEGIN
  INSERT INTO track_fts(rowid, title, artist, remixer, album, label, genre, comment, mix)
  VALUES (new.id, new.title, new.artist, new.remixer, new.album, new.label, new.genre, new.comment, new.mix);
END;
CREATE TRIGGER track_fts_ad AFTER DELETE ON track BEGIN
  INSERT INTO track_fts(track_fts, rowid, title, artist, remixer, album, label, genre, comment, mix)
  VALUES ('delete', old.id, old.title, old.artist, old.remixer, old.album, old.label, old.genre, old.comment, old.mix);
END;
CREATE TRIGGER track_fts_au AFTER UPDATE OF title, artist, remixer, album, label, genre, comment, mix ON track BEGIN
  INSERT INTO track_fts(track_fts, rowid, title, artist, remixer, album, label, genre, comment, mix)
  VALUES ('delete', old.id, old.title, old.artist, old.remixer, old.album, old.label, old.genre, old.comment, old.mix);
  INSERT INTO track_fts(rowid, title, artist, remixer, album, label, genre, comment, mix)
  VALUES (new.id, new.title, new.artist, new.remixer, new.album, new.label, new.genre, new.comment, new.mix);
END;
INSERT INTO track_fts(track_fts) VALUES ('rebuild');

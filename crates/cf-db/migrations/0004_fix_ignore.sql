-- Schema V4: Smart Fixes the user chose to ignore for a track (FIX-07). Goes with the track.
CREATE TABLE fix_ignore (
  track_id INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  fix TEXT NOT NULL CHECK (length(fix) BETWEEN 1 AND 64),
  PRIMARY KEY (track_id, fix)
) WITHOUT ROWID;
CREATE INDEX fix_ignore_fix ON fix_ignore(fix);

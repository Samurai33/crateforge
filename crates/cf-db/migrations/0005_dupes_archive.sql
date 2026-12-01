-- Schema V5: Archive (LIB-16) and the duplicate ignore list (DD-05).
-- Archived tracks stay in the library (playlists, history, links) but are hidden from the normal
-- listing and search; `date_archived` is the epoch ms they were archived at.
ALTER TABLE track ADD COLUMN date_archived INTEGER;
CREATE INDEX track_archived ON track(date_archived);

-- Pairs of tracks the user said are not duplicates. Ordered pair (a < b) by track id, so the
-- list survives path changes (Relocate) and goes with either track. Replaces the unused
-- `dupe_ignore` (path hashes) table from V1.
CREATE TABLE dupe_ignore_pair (
  a INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  b INTEGER NOT NULL REFERENCES track(id) ON DELETE CASCADE,
  PRIMARY KEY (a, b),
  CHECK (a < b)
) WITHOUT ROWID;
CREATE INDEX dupe_ignore_pair_b ON dupe_ignore_pair(b);

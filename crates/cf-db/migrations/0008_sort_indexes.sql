-- Schema V8: sort indexes for the track grid (E04 performance, PRD §5).
--
-- The grid pages by OFFSET over `ORDER BY <column>, t.id` (single-column sorts break ties by id in
-- the same direction, so one index serves ASC and DESC). Each index is partial on the live
-- (not archived) tracks, the condition every library listing carries, and holds the sort key in
-- the collation the query uses (`COLLATE NOCASE` for text), so the id window is read by walking the
-- index with no sort and no table lookups. Columns without an index fall back to a sort of narrow
-- (key, id) pairs. `PRAGMA optimize` after imports keeps the planner statistics fresh.
-- `track_archived (date_archived)` made the planner look up "= NULL" and then sort; it is replaced
-- by a partial index of just the archived rows (the `is:archived` listing).
DROP INDEX track_archived;
CREATE INDEX track_archived ON track(date_archived) WHERE date_archived IS NOT NULL;
CREATE INDEX track_live_title ON track(title COLLATE NOCASE) WHERE date_archived IS NULL;
CREATE INDEX track_live_artist ON track(artist COLLATE NOCASE) WHERE date_archived IS NULL;
CREATE INDEX track_live_album ON track(album COLLATE NOCASE) WHERE date_archived IS NULL;
CREATE INDEX track_live_genre ON track(genre COLLATE NOCASE) WHERE date_archived IS NULL;
CREATE INDEX track_live_label ON track(label COLLATE NOCASE) WHERE date_archived IS NULL;
CREATE INDEX track_live_path ON track(path COLLATE NOCASE) WHERE date_archived IS NULL;
CREATE INDEX track_live_bpm ON track(bpm) WHERE date_archived IS NULL;
CREATE INDEX track_live_key ON track(key_camelot) WHERE date_archived IS NULL;
-- Also covers the count/total-duration query of every unfiltered page.
CREATE INDEX track_live_duration ON track(duration_ms) WHERE date_archived IS NULL;
CREATE INDEX track_live_bitrate ON track(bitrate) WHERE date_archived IS NULL;
CREATE INDEX track_live_year ON track(year) WHERE date_archived IS NULL;
CREATE INDEX track_live_rating ON track(rating) WHERE date_archived IS NULL;
CREATE INDEX track_live_format ON track(format) WHERE date_archived IS NULL;
CREATE INDEX track_live_date_added ON track(date_added) WHERE date_archived IS NULL;
CREATE INDEX track_live_date_modified ON track(date_modified) WHERE date_archived IS NULL;
CREATE INDEX track_live_play_count ON track(play_count) WHERE date_archived IS NULL;
CREATE INDEX track_live_last_played ON track(last_played) WHERE date_archived IS NULL;
CREATE INDEX track_live_energy ON track(energy) WHERE date_archived IS NULL;
CREATE INDEX track_live_size ON track(file_size) WHERE date_archived IS NULL;
CREATE INDEX track_live_track_no ON track(track_no) WHERE date_archived IS NULL;

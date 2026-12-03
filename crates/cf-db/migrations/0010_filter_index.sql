-- Schema V10: covering indexes for structured searches and sorted playlists (LIB-13, PERF-01: search keystroke < 30 ms).
--
-- `bpm:120-128 key:8A`, `rating>=4`, `year:2000-2010`, `genre:house`, `tag:x` and the like match
-- thousands of tracks: through a single-column index every match costs a table lookup (the count
-- needs `duration_ms`), and `LIKE '%…%'` or `round(bpm)` read the whole table. This index holds
-- the columns those filters read, for the live tracks only, so the grid evaluates such a search
-- once over a narrow index (no table access) into an id set (`crate::library::filter_set`).
-- `bpm` leads: tempo ranges are the most common filter and become an index range.
CREATE INDEX track_live_filter ON track(
  bpm, key_camelot, year, rating, energy, genre, format, bitrate, duration_ms, color, analyzed_at,
  artist, label
) WHERE date_archived IS NULL;

-- A sorted playlist reads its track ids from this index alone (`crate::library::playlist_set`);
-- the primary key `(playlist_id, position)` doesn't hold `track_id`. Folders (`t.id IN (SELECT
-- track_id FROM playlist_track WHERE playlist_id IN ...)`) are covered too.
CREATE INDEX playlist_track_list_track ON playlist_track(playlist_id, track_id);

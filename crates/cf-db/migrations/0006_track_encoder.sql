-- Schema V6: MP3 encoder string (Xing/LAME header) for codec-aware cue offsets (SYNC-17).
-- NULL = unknown (rows imported before V6 until rescanned): offset 0.
ALTER TABLE track ADD COLUMN encoder TEXT;

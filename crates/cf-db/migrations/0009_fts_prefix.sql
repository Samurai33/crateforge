-- Schema V9: prefix indexes on the search index (PERF-01, PRD §5: search keystroke < 30 ms).
--
-- Every keystroke runs a prefix query ("b"*, "de"*). Without a prefix index FTS5 merges the
-- doclists of every indexed word that starts with those letters: tens of thousands of rows for a
-- one-letter prefix. `prefix = '1 2 3'` stores ready-made doclists for 1-, 2- and 3-character
-- prefixes, so the first keys of a word read one doclist each. Same columns, tokenizer and
-- triggers as V7; matching results are identical.
DROP TRIGGER track_fts_ai;
DROP TRIGGER track_fts_ad;
DROP TRIGGER track_fts_au;
DROP TABLE track_fts;
CREATE VIRTUAL TABLE track_fts USING fts5(
  title, artist, remixer, album, label, genre, comment, mix,
  content = 'track', content_rowid = 'id',
  tokenize = 'unicode61 remove_diacritics 2',
  prefix = '1 2 3'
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

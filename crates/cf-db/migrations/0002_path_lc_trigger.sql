-- Schema V2: keep path_lc in step with path on every update (relocate, undo/redo of a relocate).
CREATE TRIGGER track_path_lc AFTER UPDATE OF path ON track BEGIN
  UPDATE track SET path_lc = lower(new.path) WHERE id = new.id;
END;

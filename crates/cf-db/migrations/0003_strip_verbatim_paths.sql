-- Schema V3: E05 part 1 stored Windows paths with the verbatim prefix (//?/C:/…, //?/UNC/srv/…).
-- Store them as C:/… and //srv/… like every other path; the V2 trigger refreshes path_lc.
-- A row whose plain form already exists is left as is (fs_guard refuses it; it shows as missing)
-- rather than failing the migration on the UNIQUE path constraint.
UPDATE track SET path = '//' || substr(path, 9)
WHERE path LIKE '//?/UNC/%'
  AND NOT EXISTS (SELECT 1 FROM track t WHERE t.path = '//' || substr(track.path, 9));
UPDATE track SET path = substr(path, 5)
WHERE path LIKE '//?/_:%'
  AND NOT EXISTS (SELECT 1 FROM track t WHERE t.path = substr(track.path, 5));

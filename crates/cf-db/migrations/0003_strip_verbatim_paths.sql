-- Schema V3: E05 part 1 stored Windows paths with the verbatim prefix (//?/C:/…, //?/UNC/srv/…).
-- Store them as C:/… and //srv/… like every other path; the V2 trigger refreshes path_lc.
UPDATE track SET path = '//' || substr(path, 9) WHERE path LIKE '//?/UNC/%';
UPDATE track SET path = substr(path, 5) WHERE path LIKE '//?/_:%';

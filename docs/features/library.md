# Library, browsing, tags, files, history (LIB-*, TAG-*, FILE-*, HIST-*, SYS-*)

## LIB-01/07 Import & Incoming
- Add folders (recursive) → import job (ARCHITECTURE §5). Duplicate check (DD-07) on new files: exact hash hit → skip + report; fuzzy tag hit → mark "possible dupe" badge.
- Watch folders (`notify` crate, debounced 2 s, waits until file size stable for 3 s — downloads in progress). New tracks → `incoming=1`, appear in **Incoming** list with badge count. Optional auto: recipe → analyze → cue gen → add to playlist X.
- "Accept" removes from Incoming (keeps in library).

## LIB-02/03/13 Track browser & search
- Columns (all fields in `track` + computed: cues count, playlists count, tags, file path, folder, extension, missing, date added, last played, times played). Persist layout per view.
- Search box syntax (parsed in `cf-db::query`):
  - free text → FTS5 across all text fields + custom tags + path
  - `field:value` (`artist:daft`), ranges `bpm:120-128`, comparisons `rating>=4`, lists `key:8A,9A`, `tag:vocal`, negation `-genre:house`, quotes `"exact phrase"`, `is:missing`, `is:incoming`, `has:cues`, `no:art`.
  - Autocomplete fields and values.
> NOTE (E06): parser in `cf-db::query`, lenient — anything unrecognized (unknown field, bad number) is free text, so typing never errors. Text fields match `contains` (ASCII case-insensitive), `format:` matches exactly, `bpm:124` matches the rounded tempo, `key:` accepts any notation and compares Camelot, `time:`/`duration:` take `m:ss` or seconds, lists are OR, terms are AND, `-` negates any term. Field names are English in both languages (they're syntax). Free text still searches the FTS columns only; custom tags join via `tag:` (TAG-03) and path via `path:`. The command stayed `library_page` (the spec's `library_list_tracks`).
- Multi-column sort (shift+click). Column header filter popovers.
> NOTE (E06): 30 columns so far (all `track` fields shown in the UI + folder/extension; cue/playlist counts arrive with E07/E14). Sort up to 3 levels. Column layout persists locally; saved views (name + search + sort + columns) live in `setting.saved_views`. Header filter popovers are replaced by the query syntax (`field:value` with autocomplete); in-cell editing (F2) covers the text and number fields — rating, color and tags use their own controls.
> NOTE (E04): type-ahead (UX.md §2): printable keys typed in the grid (no Mod/Alt, not editing) build a prefix that resets after 700 ms and jump to the first row whose sort-column value starts with it (case/diacritics-insensitive; the first column when unsorted); the jump is announced in the grid's live region. A sequence already running takes every character, including Space and letters that are app shortcuts (`t`); a sequence can't start with Space (marks the row) or a plain key an app shortcut owns, so `T` still opens the tag picker (`isPlainShortcutKey`, fed by `useShortcuts`, follows user rebinding). The grid asks `onTypeAhead(prefix, columnId)`; the library answers from the loaded pages only today — a backend lookup (first position for sort+filter+prefix) can replace it without touching the grid.

## LIB-05 Player
Rust-side playback (`cpal` + symphonia) to avoid webview audio limits on formats like AIFF/ALAC; UI controls via commands; position events 30 Hz. Keys: Space play/pause, ←/→ seek 1 bar, 1–8 jump hot cue, ↑/↓ next/prev track (auto-play option), Shift+←/→ ±10 s.
> NOTE: Space marks rows in the grid (UX.md §2), so in the grid **Enter / double-click plays** the focused track; Space toggles play/pause when focus is anywhere else. ←/→ seek one bar from the track's BPM tag (2 s when it has none) until E13 grids exist. Hot cues 1–8 arrive with cues (E14); ↑/↓ move the grid focus without auto-play for now.
> NOTE (E06): the grid now has APG cell navigation, so ←/→ move between cells there; seeking keeps Shift+←/→ (anywhere) and plain ←/→ outside the grid. Space works while a slider has focus (sliders don't use it), so click-to-seek then Space plays.
> NOTE: Output is the system default device at its default rate, f32; other rates are resampled (rubato, polynomial). Position = seek point + frames the audio callback played, so it never drifts from what is heard.

## LIB-06 Inspector
Tabs: Tags (editable), Cues/Grid (mini editor), File (path, format, bitrate, hashes), Playlists (membership), History, Sync (per-app link status).
> NOTE (E06): tabs Tags · File · Cues · Playlists · History · Sync. Cues and Playlists are read-only lists until E14/E07 bring their editors; Sync lists `app_link` rows until E10 adds status; File has no hashes until E09 computes them. History shows the track's own change log (`edit_log`, newest 200), including undone entries.

## LIB-15 Library health (Home)
- Sidebar **Home** (and palette "Go to Home") opens a page with counts — tracks, added this week, distinct
  genres, last backup age (overdue = icon + "Overdue" text, not color alone) — and two groups of items:
  - **Fix now**: tracks whose file is missing (Show tracks · Relocate), backup older than 7 days or never (Back up now).
  - **Suggestions**: Quick Fix suggestions (open Quick Fixes), tracks with no BPM or key (`no:analyzed`),
    tracks with no cues (`no:cues`), empty playlists (move all to Recently deleted, one undo), more than 40
    genres (open genre cleanup, FIX-05).
- Each item: **Snooze** (hidden for 7 days) or **Dismiss** (hidden until "Show n hidden items" at the bottom).
  Stored in `setting.health_hidden` as `{item: until_ms}`.
> NOTE: "analyzed" = analyzed by us *or* BPM + key present from tags/an import, so a freshly imported
> Rekordbox library isn't flagged before B2 analysis exists. Search flag `is:analyzed` uses the same rule.
> NOTE: "Back up now" takes the same snapshot as the automatic pre-write backup (in `backups/auto/`, pruned
> with them) until E11 adds the full backup policy. "Last sync" is added with E10. Home is not the start
> screen yet; the start-screen choice is SYS-11 (E11).

## LIB-08/14 Missing files & portable library
- Check job: stat every path (parallel), set `missing`. Smartlist rule `file_missing`.
- Relocate: user chooses root folders → index filenames → match by (filename, size) → (filename) → (partial hash). Preview → apply.
- Drive remap table: `{"E:\\Music": "/Volumes/DJ_SSD/Music"}` applied at read time; "portable mode" stores paths relative to drive root + volume name/UUID.
> NOTE (E05): the check job counts a file as present only if its (remapped) path exists inside an approved folder, so an unplugged drive reads as missing and is never probed outside the roots. Relocate matches name+size, then name alone when it is the only candidate; partial-hash matching arrives with hashes (E09). Name-only matches start unselected in the review. Proposals stay in Rust; the UI sends back only track ids. A relocate is one undo batch (path + missing).
> NOTE (E05): the folder chosen for a Relocate search (and a remap target) becomes an approved library folder, like an imported one. Removing approved folders needs the Settings page (SYS-05, E11); until then the list only grows.
> NOTE (E05): remap rules live in `setting.drive_remap` (`[[from, to]]`, stored-path form, longest prefix wins, ASCII case-insensitive); the new folder always comes from the native picker and becomes an approved root. Importing the remapped folder itself still adds its files as new tracks; portable mode (paths relative to a volume) is not built yet — tracked for a later epic.
> NOTE (E05): Windows paths are stored without the verbatim prefix (`C:/…`, `//server/share/…`); migration V3 rewrites rows imported before.

## LIB-09 Album art
Read embedded (lofty) → thumbnails cache. Replace/paste/drag image; embed on "write tags". Bulk fetch via ONL providers (TAG-05).
> NOTE (E05, read side): the importer reads the front cover (else the first picture) in the same pass as the tags and stores one 256 px JPEG per distinct picture, `cache/art/<sha256 of the original>.jpg`; the UI scales it for 36–160 px, so there is no separate 64 px file. `track.art_sha`: NULL = not checked yet (rows from before E05 are re-read once on the next import), `''` = no usable cover. Undecodable or > 20 MiB pictures are skipped, never fatal.

## LIB-10 Track Timeline (P1)
Horizontal strip of tracks of a playlist: width ∝ duration, color by key (Camelot color wheel), line charts BPM & energy above. Click selects track in table. Drag to reorder.

## LIB-11 Stats (P1)
Totals, size on disk, formats, genres top N, BPM histogram, key wheel heatmap, tracks added per month, most played, never played, analysis coverage, missing count. Recharts.

## LIB-12 Undo
Ctrl/Cmd+Z / Shift+Z over `edit_log` batches; History panel lists batches ("Smart Fix: remove_original_mix — 312 tracks") with "Revert".

## TAG-01..08
- Inline edit cell (Enter/Tab), bulk edit dialog: per field mode `keep | set | clear | prepend | append | replace(regex)`; "Mixed" placeholder for differing values.
> NOTE (E06): editing — in the grid, F2 edits the active cell in place (Enter saves, Escape cancels, Tab moves on; Enter alone still plays); in the inspector each field saves on Enter/blur. F2 on a non-editable cell (or outside the grid) opens the inspector's Tags tab. One undo batch per save. The UI edits only `cf_db::edit::EditField` (no path/missing); values are parsed in Rust.
> NOTE (E06): bulk edit and find & replace always preview before applying (Apply stays disabled until a preview); apply is a write job and one undo batch. Find & replace runs on the selection, or on the whole current list when nothing is selected. Regex uses Rust `regex` syntax (linear time; no look-around/backreferences), literal mode escapes the pattern and treats `$` in the replacement as text. The bulk dialog offers title…comment, year, BPM, key and rating; tag chips join with TAG-03.
> NOTE (E06): ratings & colors — colors are the 8-color DJ palette (`cf_core::color`) stored as RGB; `color:` matches stored values exactly, so importers (E10) must snap foreign colors to the palette when storing (display already snaps). Keys: Alt+0–5 rate the selection, Alt+Shift+1–8 color it, Alt+Shift+0 removes the color (plain digits stay reserved for hot cues, LIB-05).
> NOTE (E06): custom tags — tagging/untagging is undoable (`edit_log` entity `track_tag`); renaming and deleting tags/categories is not (delete asks twice and names the track count). The tag panel lives in the inspector; number keys 1–9 work while a tag button has focus (globally they stay reserved for hot cues). Dragging tags onto tracks and free-text search over tag names are not built yet (use `tag:`); category order is creation order.
- Custom tags (TAG-03): categories with color; tag chips column; tag panel for fast toggling with number keys; drag tags onto tracks. Mapping to file/app fields per sync.md §4.
- TAG-05 Find Tags: providers in `cf-online` behind `TagProvider` trait — **MusicBrainz** (free, 1 req/s, set User-Agent with app name only), **Discogs** (user token), **Beatport** (search page / API if available — VERIFY ToS), **Spotify** (client credentials: year, popularity), **iTunes Search API** (free art), **Deezer** (free). Matching: artist+title+duration ±5 s scoring; show candidates with confidence; user picks or auto-accept ≥ 0.9.
- TAG-07 write: lofty write ID3v2.4 (option v2.3 for older CDJs), keep unknown frames, SAFE-03 guard.

## FILE-01..04
- Rename template: `{artist} - {title}{ (remixer Remix)}` with sanitization per OS; preview; conflicts get ` (2)`.
- Organize template: `{genre}/{artist}/{title}.{ext}`; move with `file_ops_log`; update paths + `app_link` (next sync relinks in apps).
- Convert (P2): ffmpeg sidecar (bundled LGPL build) — keep tags, cues in DB, mark old file to trash.
- Trash via `trash` crate; "Recently deleted" in app.

## HIST-01/02
Sessions list (date, app, location, rating, notes); open session = playlist view; "create playlist from session". Columns `times_played`, `last_played` aggregated from history + app play counts.

## SYS-01 Backups
Rolling: before every mutating job + daily; keep last 20 + 1/week for 3 months. Restore UI (Time Machine list). Backup = SQLite `VACUUM INTO` + zstd.
> NOTE (E11): files `<ms>-<job<id>|daily|manual>.db.zst` in `backups/auto/`; retention = newest 20 automatic +
> newest per ISO week for 13 weeks; manual backups are never pruned. The daily backup runs at startup when the newest
> backup is > 24 h old. Restore is a write job (so the current library is backed up first = undo): decompress with a
> cap of max(1 GiB, 4 × library size) ≤ 4 GiB, open untrusted (`trusted_schema=OFF`, defensive), schema must equal
> what our migrations build for that `user_version`, `integrity_check`, then SQLite online backup into the live DB and
> migrate. The diagnostic bundle (SYS-10) keeps no folders or track file names (`<file>.mp3`), only counts of track lists.

## SYS-03 Local API (P1)
`axum` on `127.0.0.1:<port>`, bearer token shown in settings. REST: `/tracks?q=`, `/tracks/:id`, `/playlists`, `/playlists/:id/tracks`, `PATCH /tracks/:id`, `/player/{play,pause,load}`. OpenAPI generated (`utoipa`).

## TAG-10 Edit recipes
- **Edit recipe…** (palette; inspector when several tracks are selected) on the selected tracks: an ordered
  list of up to 32 steps — copy / move / merge / swap / split fields, prefix / suffix, case (Title, Sentence,
  UPPER, lower), clean text (brackets, emoji, special characters, file extension), number +/− (clamped to the
  field's range), `#hashtags` → custom tags (category created if needed), replace tag, clear tags (all or one
  category), mark / unmark Incoming, remove from all playlists, date added from the file's modified time.
- Steps run in order per track (a later step sees earlier results). **Preview** is the real write in a
  rolled-back transaction, so it lists exactly what apply will change. **Apply** is a write job (backup first)
  and one undo step, playlist removals included.
> NOTE: saving and sharing recipes is FIX-03 (B2); here a recipe lives only in the dialog. Cue and grid
> recipe steps are TAG-11 (B2). Copy/move/merge can read number fields but only write text fields.

## E25 — Library depth (LIB-17/18/19/20/25, TAG-12, SAFE-08)
Schema: `crates/cf-db/migrations/0007_library_depth.sql` (source of truth).

### LIB-17 Extra fields
- Text: **Mix, Producer, Lyricist, Publisher, Comment 2, Extra 1, Extra 2**. Scores: **Danceability, Popularity,
  Happiness** on the Energy scale (1–10, empty = unknown). **Date Archived** (V5) becomes a visible column.
- Every extra field is a browser column, an inspector field, a bulk-edit / find & replace / recipe field, a query
  field (`mix:`, `producer:`, `lyricist:`, `publisher:`, `comment2:`, `extra1:`, `extra2:`, `danceability:`,
  `popularity:`, `happiness:`, `archived:` date) and a smartlist field. Free text (FTS) also covers Mix.
- Read from files: Mix ← subtitle (ID3 `TIT3`, Vorbis/APE `SUBTITLE`, MP4 equivalent); Producer ← lofty
  `Producer`; Lyricist ← lofty `Lyricist`; Publisher ← lofty `Publisher` **only when the file also has a
  Label**, because Label already falls back to Publisher (one frame never fills two fields). Comment 2, Extra 1/2
  and the three scores have no file source in B1 (user, DJ-app import, later lookups TAG-05).
- DJ apps: each adapter maps an extra field only to a native attribute its format documents (`docs/formats/`);
  anything else stays in our library and is reported in the field compatibility matrix (SYNC-16).

### SAFE-08 Field provenance + locks
- `field_meta(track_id, field, source, locked, at)`: `source` ∈ unknown · user · file · import · fix · analyzer ·
  mik · lookup. Every writer records its source: direct edits, bulk edit, find & replace, recipes, cleanup
  screens, duplicate merge = `user`; Smart Fixes = `fix`; scanner and Reload tags = `file`; DJ-app import =
  `import`; `analyzer`/`mik`/`lookup` are reserved for B2/V1 writers.
- **A locked field is changed only by a direct edit** (inspector, in-cell F2, rating/color keys — the user typed
  that value for those tracks) **and by undo/redo**. Every other writer skips locked fields and reports how many
  it skipped; previews (bulk edit, find & replace, recipes, Smart Fixes, cleanup screens) show the skip count
  before apply, so nothing is silently dropped.
- Lock / unlock: inspector lock toggle per field and "Lock fields…" for the selection (palette); one undo step.
- Search: `locked:genre` (that field locked), `is:locked` (any field locked). Inspector shows each field's source.
> NOTE: rescans (import of known files) and DJ-app imports never overwrite a locked field; a rescan also keeps
> fields whose source is `user` only when they are locked — unlocked fields follow the file, as before.

### LIB-19 Reload tags from file
- "Reload tags from file…" (palette, inspector, track context) on the selection: pick fields (or All); a write
  job re-reads the files (through the approved roots + drive remap), rechecks existence (`missing`) and duration,
  and writes the chosen fields from the file. **One undo step per field** (batch label names the field), plus
  one for existence/duration. Locked fields are skipped and counted. Unreadable files are reported, not fatal.

### LIB-20 Find broken tracks
- Utilities → "Find broken tracks": a read job decodes every file (selection, current list or whole library)
  with symphonia, discarding samples, 30 s budget per file, `catch_unwind`, rayon bounded. Result per track in
  `track_check`: ok · corrupt (decoder errors beyond a small tolerance) · truncated (decoded length < 97 % of the
  container's declared length) · unreadable · timeout. Unchanged files (same size + mtime, previously ok) are
  skipped unless "Check again" is ticked.
- Report view: counts per status and a list (title, artist, status as icon + text, detail), actions: show in
  library (`is:broken`), archive, copy report (CSV). Search: `is:broken`, `check:<status>`.

### LIB-25 Notification center
- Every action that writes an undo batch posts a notification: label, time, count, **Undo** (only on the newest
  batch that is not undone — undo is a stack) and **Details** (what changed: per track field old → new, paged,
  from `edit_log`; non-track entities summarized by kind and count). The status bar message of a finished bulk
  action carries the same Undo · Details buttons.
- Toolbar bell (Lucide `Bell`, labelled) opens the center: the last 100 batches from the database (so it
  survives restarts), newest first; failed jobs stay in the job tray.

### LIB-18 Browser extras
- Status icon columns: **Analysis** (analyzed / not analyzed per the LIB-15 rule) and **File** (ok · missing ·
  broken · archived), icon + accessible text, sortable.
- Match highlighting: free-text search terms are highlighted in text cells (`<mark>`, token colors, diacritics- and
  case-insensitive), not only by color (mark also underlines).
- Active-filters bar under the search box: one chip per parsed term (backend `query_explain`, same parser as the
  search), remove one, clear all, "Save as smartlist" (PL-11).
- Status bar: list name · n selected / total · total duration of the list (and of the selection when > 1).
- Per-list view memory: sort, search, scroll position and focused row per list (library, each playlist,
  Incoming, Archive…), UI state persisted locally.
- Compatible-key highlight: while a track is loaded in the player, key cells of compatible tracks show a pill
  with an icon (not color alone). Rule from Settings (SYS-11): harmonic = same key, ±1 on the wheel, relative
  major/minor; fuzzy = harmonic + ±2 and +7 (energy boost) and the parallel key.

### TAG-12 Custom tags extras
- Reorder categories and tags (drag with keyboard alternative: Move up / Move down); order is `sort_index`.
- **T** opens a type-to-filter tag popup for the selection: typing filters tags, the first nine are numbered,
  1–9 or Enter toggles the tag on the selected tracks (one undo step each), Escape closes.
- Custom Tags page (sidebar): pick tags → the track list shows tracks with any picked tag of a category (OR) and
  matching every category with picks (AND); it builds a normal search (`tag:a,b tag:c`) so the filters bar and
  "Save as smartlist" work on it.

> NOTE (E25, as built): only tag metadata can be locked — location, flags, dates, play count and duration belong to
> other features. A fresh import writes no `field_meta` rows (source reads "unknown") so a 50k import stays within
> budget; rescans and DJ-app imports record their source only for fields they change. Reload tags writes text fields
> as the file has them (an empty tag clears the field) but numbers (BPM, key, year, track/disc, rating) only when the
> file has a value, so values from DJ apps are not wiped by a bare file. Totals use SQLite `total()` (float) so a
> hostile duration can't overflow the list query. Tag reorder is Move up / Move down (in Manage tags); drag-and-drop
> and reorder undo are not built. Reload tags is in the palette only (no inspector or row menu entry yet).
> Incoming/Archive have no list source of their own yet, so view memory covers the library and playlists.
>
> NOTE (E25): the plain `T` shortcut opens the tag picker from the track grid (Lexicon parity); it does not fire from the playlist tree (RAC type-ahead owns plain keys there). Grid type-ahead (UX.md §2, not built yet) must not start on a key bound to a plain-letter shortcut, and both are remappable. In the picker, plain 1–9 toggle only from the results (or with an empty search box); Alt+1–9 toggle from anywhere.

> NOTE (E04): app zoom (WCAG 1.4.4) is the root font size, 75-200 % in steps (75, 90, 100, 110, 125, 150, 175, 200), kept in `localStorage` (`cf.zoom`) and changed with Mod+= (also Mod+Shift+=), Mod+- and Mod+0 or the palette (Zoom in / out / Reset). Everything sized in rem scales with it; the grid's row height (1.5 × the root font, 24 px at 100 %) and header follow it, so zoomed text is never clipped. The shell measures its width in rem: when the main view would get less than 40 rem, the inspector gives way first, then the sidebar. A hidden panel is not lost: its toolbar toggle (and Mod+I for the inspector) "peeks" it over the main view until Escape (also from inside the list or grid), a toggle press, a press or focus move outside it, or picking a view (focus then goes to the content); the user's own open/closed choice (`sidebarOpen`/`inspectorOpen` in the UI store) is never overwritten, and the panel docks again once there is room. The toolbar and player bar wrap instead of scrolling the window.
>
> NOTE (E04): feedback rules. Errors (including `busy` and `conflict` from undo/redo and failed jobs) show in the visible error bar until dismissed. Every other status message (undo/redo done, nothing to undo, zoom level, job finished) is also shown in a notice above the grid that auto-dismisses after about 6 s, pauses while hovered or focused (WCAG 2.2.1) and has a Dismiss button; the sr-only live region still announces it. A finished bulk action keeps its inline Undo / Details notice (the plain copy is hidden while it shows the same text). No second toast system and no slide animation.
>
> NOTE (E04): Manage tags reorders categories and tags by drag and drop (React Aria drag-and-drop on a GridList; the grip button also starts a keyboard drag, Enter/Space then arrows then Enter). Tags can only be dropped inside their own category. Move up / Move down stay as the non-drag alternative (WCAG 2.5.7), and both paths announce "Moved X to position N of M" in the dialog's status line. Rows use `keyboardNavigationBehavior="tab"`: arrows move between rows, Tab and the arrow keys work normally inside the name fields.

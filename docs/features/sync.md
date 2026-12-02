# Sync & conversion (SYNC-*, SAFE-01/02/05)

Our library is the master. Each DJ app is a **target** implementing one trait. Formats: `docs/formats/dj-formats.md`.

## 1. Adapter trait (`cf-formats`)
```rust
pub trait DjAdapter: Send + Sync {
    fn app(&self) -> DjApp;                               // Rekordbox, Serato, Traktor, Engine, VirtualDj, Mixxx, Djay
    fn detect(&self) -> Vec<TargetLocation>;              // auto-find DB paths (incl. USB drives)
    fn is_running(&self) -> bool;                         // sysinfo process check
    fn capabilities(&self) -> Caps;                       // max_hot_cues, memory_cues, loops, multi_grid, colors, smart_lists, ratings
    fn read(&self, loc: &TargetLocation, p: &Progress) -> Result<Snapshot>;   // full model of the target
    fn plan(&self, ours: &Snapshot, theirs: &Snapshot, opts: &SyncOptions) -> Result<SyncPlan>;
    fn apply(&self, loc: &TargetLocation, plan: &SyncPlan, p: &Progress) -> Result<ApplyReport>;
}
```
`Snapshot` = tracks (with cues, grid, tags), playlists tree, history — normalized `cf-core` types.
`SyncPlan` = list of `Change { kind: Add|Update{fields}|Delete|Reorder, entity, reason }`. Rendered as the diff UI.

## 2. Modes
| Mode | Behavior | Default |
|---|---|---|
| **Merge** (export) | Add new, update changed fields per mapping. **Never deletes.** | ✅ |
| **Playlists only** | Only selected playlists + their tracks | |
| **Modified only** | Only tracks with `date_modified > last_synced_at` | |
| **Mirror** | Target becomes exactly ours (deletes). Red confirm + typed "MIRROR" | |
| **Import** | Target → us. Merge into existing library (never overwrite our newer edits) | |
| **Two-way** (P1) | 3-way merge using `app_link.last_synced_hash` as base; conflicts shown side-by-side | |

## 3. Track identity / matching
1. `app_link(track_id, app, external_id)` if exists.
2. Normalized path (case-insensitive on mac/win, volume remap applied).
3. Fallback: filename + size; then partial hash. Unmatched → "Relocate?" list, never silently dropped.

> NOTE (E10, `cf_db::snapshot`): Import mode is one transaction and **not undoable** (like folder import); the caller backs up first. Streaming references are stored with path `stream:<uri>` (`track.path` is NOT NULL UNIQUE) and exported back as `stream_uri`. Name+size fallback only matches when exactly one library track fits. The track `mix` field has no column yet and is not imported. Export leaves out archived tracks and smartlists (no stored entries; SYNC-14), and gives `external_id` = our track id and the key in musical notation.

> NOTE (E10): on export, a track we synced before takes the target's id from `app_link` (SAFE-12), so a
> relocated file updates the app's entry (Traktor rewrites LOCATION and playlist keys); an unlinked track whose
> own id collides gets a `cf:` prefix. Sources without ids of their own (M3U, folders) import by path only and
> write no `app_link`.

> NOTE (E26): importing from an app records the folder its lists went into (`setting` `import_folder.<app>` = playlist
> id). Exporting to the **same** app unwraps that folder (its children take its place, wherever it sits), so the app's
> own playlists/crates match on the way back instead of returning nested under "Serato DJ" / "Rekordbox" as duplicates.
> The last import wins; deleting or renaming the folder keeps the id (a deleted folder is simply not exported).
> The other direction: a verified export records which of our lists became top-level lists in the app (`setting`
> `exported_lists.<app>` = JSON ids, not those under the import folder). Importing that app again puts a top-level
> list with the same name and kind back into **that** list instead of a copy under the import folder. These are the
> user's own lists, so (SAFE-01) the import only **appends** tracks the list doesn't have yet, in the app's order, and
> never removes one; the preview names the lists that get tracks (`ImportReport.listsUpdated`). Renamed or deleted
> lists fall back to the import folder.

## 4. Field mapping (SYNC-08) — per target, saved in settings
- Each of our fields → target field or `none`. Defaults sane per app.
- Custom tags → `comment` (format `#Vibe:Dark #Situation:Peak`, configurable prefix/separator) or `grouping` / `genre` append.
- Rating 0-5 ↔ app scale. Color index ↔ app palette (nearest RGB, ΔE in Lab).
- Key notation choice per target (Camelot / Open Key / musical / app native).
- **Grid protection (ANA-08)**: per app toggle "Don't touch my grids": if target track has a grid, keep it; only write grids for tracks without one.
- **Cue policy**: `write_cues: never | if_target_empty | merge_slots | overwrite` (default `if_target_empty`).

## 5. Cue conversion (SYNC-11)
- Hot cue slots beyond target max → convert to memory cue if target supports memory, else drop with warning in report.
- Traktor/Serato have no memory cues → option: drop | map to free hot slots (from the end) | store in comment.
- Loops: target without stored loops → hot cue at loop start labeled "LOOP 8".
- We always keep hot and memory separate internally (SAFE-03). Never merge on import.
- Times: internally ms `f64`; convert per format (seconds, samples, ms). Respect MP3 encoder delay offsets per app (see formats doc §MP3 offset).

> NOTE (E10): SYNC-17 offsets are applied (export: ours → app before any target cue/grid is kept; import:
> app → ours) from the MP3 encoder tag we now store (`track.encoder`, migration 0006; old rows get it on rescan).
> The table values stay VERIFY; per-track beatshift detection and click-track fixtures need the analysis
> pipeline and move to E13 (Beta 2). SYNC-21 folders: "Import folder as playlists" imports the folder, then one
> playlist per folder with audio files, nested folders mirrored, under a top folder named after it (a folder
> with files and subfolders gets a same-named playlist as its first child).

## 6. Safety pipeline (SAFE-01/02/05) — every apply
1. `is_running()` → block with "Quit <app>" button or "Queue until closed" (poll every 5 s).
2. Backup target DB/files to `backups/<app>/<ts>/` (and Serato GEOB frames of touched files: SAFE-03).
3. Show plan diff (counts per change kind, expandable). Deletions unchecked by default.
4. Apply inside transaction where possible (SQLite targets); XML targets write to temp + atomic rename.
5. **Verify**: `read()` again → compare to expected (track count, playlist membership & order, cue counts per track). Mismatch → show report and offer one-click rollback (auto-rollback if setting on).
6. Update `app_link.last_synced_hash`, write sync log.

## 7. Smartlists to targets (SYNC-14)
If `caps.smart_lists` can express rule → write native smart list; else write static playlist named `<name>` in folder `CrateForge Smart`, refreshed every sync.

## 8. History import (HIST-01)
Each adapter's `read()` returns history sessions (rekordbox history playlists, Serato `History/Sessions`, Traktor `History/*.nml`, Engine `Information`/history tables). Dedupe sessions by (app, started_at).

## 9. UI
Sync page: one card per detected target (icon, path, last sync, status). Buttons: Import · Sync (mode dropdown) · Settings (mappings). Plan diff modal → Apply → progress → verification report.
> NOTE (2026-12-01, ADR-0005 amendment): Import and Sync dialogs show, before running, how many playlists and
> tracks the action covers and the last sync time; the primary button shows its shortcut (Mod+Enter); a short
> explainer at the top can be dismissed (remembered); a target that can't be read yet gets an actionable error
> next to the picker ("Open and close Serato once so it creates its database"), never a disabled button alone.

> NOTE (E12 gate): Traktor NML holds one BPM per track plus grid anchors and no cue colors. A Traktor export now
> lists "cue colors" and, when a track's grid has more than one tempo, "tempo changes" under "left out", and
> Traktor/Serato exports leave streaming references (no local file) out instead of failing verify.

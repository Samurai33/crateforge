# PRD — CrateForge (Lexicon-parity DJ library manager)

## 1. Vision
One master library that a DJ edits once and syncs to every DJ app. Clean metadata, perfect cues and
grids, zero duplicates, never lose a playlist. Parity with **Lexicon DJ** first, then beat it on
speed (Rust core) and on offline/privacy.

## 2. Users
- **Club/mobile DJ** with 5k–150k tracks, uses 1–3 DJ apps (e.g. Rekordbox for USB, Serato at home).
- **Migrator**: switching DJ app, needs lossless conversion of cues/loops/grids/playlists.
- **Digger**: buys from Beatport/Bandcamp weekly, needs Incoming → tag → cue → playlist fast.

## 3. Non-goals (v1)
Mixing/performance engine, DVS, streaming playback (only metadata/charts), cloud-first accounts,
picture/generic-file dedupe (dupeGuru Picture/Standard modes — out of scope).

## 4. Feature catalog (parity matrix)
Release (ADR-0005): **B1** = Beta 1 (Library, Clean & Convert), **B2** = Beta 2 (Analysis & full sync), **V1** = v1.0 parity, **P2** = post-1.0.
ANA-08 (grid protection) ships in B1 because it governs exports of imported grids.
Source: Lexicon official features page / manual index / changelog / press (see §7).

### LIB — Library & browsing  → `features/library.md`
| ID | Feature | Rel |
|---|---|---|
| LIB-01 | Import library from any supported DJ app (see SYNC) and from folders | B1 |
| LIB-02 | Track browser: virtualized table, 40+ columns, column chooser/reorder/resize, multi-sort | B1 |
| LIB-03 | Instant search (FTS5) + column filters + saved views | B1 |
| LIB-04 | Sidebar: playlists tree (folders), smartlists, Quick Fixes, Utilities, Incoming | B1 |
| LIB-05 | Audio preview player with waveform, cue/loop markers, seek, keyboard nav | B1 |
| LIB-06 | Track inspector panel (all tags, cues, grid, file info, history) | B1 |
| LIB-07 | Watch Folders & Incoming Tracks (auto-import new files into an Incoming list) | B2 |
| LIB-08 | Missing/broken file detection + Relocate (by filename/size/hash, bulk) | B1 |
| LIB-09 | Album art: view, embed, replace, bulk fetch | V1 |
| LIB-10 | Track Timeline (visual overview of a playlist: BPM/key/energy flow, click to select) | V1 |
| LIB-11 | Statistics page (genres, BPM/key distribution, growth, file formats, most played) | V1 |
| LIB-12 | Undo/redo for all edits + action history log | B1 |
| LIB-15 | Library health home page: missing files, duplicates, tracks without BPM/key/genre, Quick Fix counts — each with a "fix" action | B1 |

### TAG — Metadata & editing → `features/tags.md`
| ID | Feature | Rel |
|---|---|---|
| TAG-01 | Inline edit + bulk edit (multi-select, per-field set/append/replace/clear) | B1 |
| TAG-02 | Find & replace / regex across fields | B1 |
| TAG-03 | Custom Tags with categories (e.g. Vibe, Situation, Instruments), colored chips | B1 |
| TAG-04 | Map custom tags → Comment/Genre/Grouping on sync | B1 |
| TAG-05 | Find Tags & Album Art (online lookup: MusicBrainz, Discogs, Beatport, Spotify, iTunes, Deezer) with review/diff UI | V1 |
| TAG-06 | Fill missing tags (Year, Label, Genre, Energy, Popularity) in bulk | V1 |
| TAG-07 | Write tags to files (ID3v2.3/2.4, Vorbis, MP4, APE) — opt-in | B2 |
| TAG-08 | Ratings, colors, play count, "date added" preserved across apps | B1 |
| TAG-09 | Auto genre custom tag on new tracks (setting) | P2 |

### FIX — Smart Fixes / Quick Fixes → `features/smart-fixes.md`
| ID | Feature | Rel |
|---|---|---|
| FIX-01 | Smart Fixes framework: scan → preview diff → apply → undo | B1 |
| FIX-02 | Built-in fixes (see spec: ~25 fixes: remove "(Original Mix)", extract feat., fix casing, trim, URL junk, track numbers in title, artist/title swap, key notation, etc.) | B1 |
| FIX-03 | User Recipes: chain fixes + custom regex rules, save/share as JSON | B2 |
| FIX-04 | Auto-apply recipe to Incoming tracks | B2 |

### PL — Playlists & Smartlists → `features/playlists.md`
| ID | Feature | Rel |
|---|---|---|
| PL-01 | Playlists + folders, drag & drop, manual order, duplicates-in-playlist warning | B1 |
| PL-02 | Smartlists: nested AND/OR rules over any field incl. custom tags, File Missing, In-playlist, history | B1 |
| PL-03 | Smartlist Generator (wizard: build many smartlists from a template, e.g. per genre × BPM range) | V1 |
| PL-04 | Playlist tools: merge, split, intersect, export M3U8/CSV/TXT, print | V1 |
| PL-05 | Harmonic sort / energy sort of a playlist | P2 |
| PL-08 | Starter smartlists (templates: best of a genre tag, harmonically compatible, recently added, most played) + rule summary chips next to each smartlist | B1 |

### ANA — Analysis & performance data → `features/analysis.md`
| ID | Feature | Rel |
|---|---|---|
| ANA-01 | Waveform generation (overview + detailed, 3-band color) cached | B2 |
| ANA-02 | BPM + beatgrid (static + dynamic/multi-segment), first downbeat detection | B2 |
| ANA-03 | Key detection (Camelot/Open Key/musical) | B2 |
| ANA-04 | Energy rating 1–10 | B2 |
| ANA-05 | Cue Point Generator: detect intro/drop/breakdown/outro/fade-out, templates with names+colors, snap to 4-bar grid | B2 |
| ANA-06 | Cue/loop editor: 16 hot cues, memory cues, loops, labels, colors | B2 |
| ANA-07 | Beatgrid editor: nudge, set downbeat, half/double, tap | B2 |
| ANA-08 | "Don't touch my grids": per-app protection of existing grids on sync | B1 |
| ANA-09 | Analysis queue: background, resumable, uses all cores, skip already analyzed | B2 |

### DD — Find Duplicates (dupeGuru-grade engine) → `features/duplicates.md`
| ID | Feature | Rel |
|---|---|---|
| DD-01 | Scan types: Exact file (hash), Audio content (fingerprint), Tags (fielded), Filename, Filename-Fields, Fields no-order | B1 |
| DD-02 | Fuzzy word matching: threshold %, word weighting, similar-words | B1 |
| DD-03 | Results grouped with a "keeper"; reprioritize by ordered criteria (bitrate, format, duration, has cues, in more playlists, date added, folder…) | B1 |
| DD-04 | Merge duplicates: keep one, **transfer playlists/cues/tags/history** to keeper, then trash/move others | B1 |
| DD-05 | Review UI: dupes-only view, delta values, filter, ignore list, A/B preview | B1 |
| DD-06 | Reference folders (never deleted), excluded folders | B1 |
| DD-07 | Duplicate check on Incoming (warn before import) | B2 |

### SYNC — Conversion & sync with DJ apps → `features/sync.md`, `formats/dj-formats.md`
| ID | App / feature | Rel |
|---|---|---|
| SYNC-01 | Rekordbox 6/7 — XML import/export (B1); master.db/USB read & write (V1) | B1 |
| SYNC-02 | Serato DJ Pro/Lite incl. 4.0 database, crates, GEOB markers — read (B1), write (B2) | B1/B2 |
| SYNC-03 | Traktor Pro 3/4 (collection.nml) | B1 |
| SYNC-04 | Engine DJ (m.db SQLite, incl. USB drives) | B2 |
| SYNC-05 | VirtualDJ (database.xml + .vdjfolder) | B2 |
| SYNC-06 | djay Pro | P2 |
| SYNC-07 | Apple Music/iTunes XML import | B1 |
| SYNC-08 | Field mapping per target app (custom tags→comment, color maps, rating) | B1 |
| SYNC-09 | Two-way sync with diff/conflict view; "sync only changes" | V1 |
| SYNC-10 | Pre-sync safety: detect target app running, auto backup target DB | B1 |
| SYNC-11 | Cue limits & conversions (16→8 hot cues, memory→hot for Traktor, color quantization) | B1 |

### FILE — File management → `features/files.md`
| ID | Feature | Rel |
|---|---|---|
| FILE-01 | Rename files from tags (template) | V1 |
| FILE-02 | Move/organize into folder structure template | V1 |
| FILE-03 | Convert formats (FLAC/WAV/AIFF→MP3/AAC/AIFF) keeping metadata+cues, update library refs | P2 |
| FILE-04 | Trash with undo; consolidate library to one folder | V1 |

### HIST — History & stats
| ID | Feature | Rel |
|---|---|---|
| HIST-01 | Import play history from DJ apps; sessions with date/location/rating/notes | V1 |
| HIST-02 | "Played at", "times played", "last played" columns & smartlist rules | V1 |

### ONL — Online
| ID | Feature | Rel |
|---|---|---|
| ONL-01 | Beatport/charts browser with "in library?" matching | P2 |
| ONL-02 | Streaming service track references (Beatport/Tidal/SoundCloud) in playlists | P2 |

### SYS — Platform
| ID | Feature | Rel |
|---|---|---|
| SYS-01 | Automatic local backups (rolling, before every sync/fix) + restore | B1 |
| SYS-02 | Cloud backup to user's own storage (S3/Dropbox/folder) | P2 |
| SYS-03 | Local HTTP API (localhost, token) for scripts/controllers | V1 |
| SYS-04 | Plugins (JS sandbox over Local API) | P2 |
| SYS-05 | Settings, keyboard shortcuts editor, command palette | B1 |
| SYS-08 | First-run guide (no account): language, "which DJ app do you come from?" → the right import, with counts before importing | B1 |
| SYS-09 | Native menu bar (File, Edit, Library, View, Go, Backup, Help) per UX.md §3, every item also in the command palette | B1 |
| SYS-06 | Auto-update (Tauri updater), crash reporting opt-in | V1 |
| SYS-07 | Mobile companion | P2 |

### SAFE / community-driven additions → `docs/COMMUNITY.md` (full evidence + rationale)
| ID | Feature | Rel |
|---|---|---|
| SAFE-01 | Non-destructive sync by default (merge, never delete without explicit tick) | B1 |
| SAFE-02 | Post-sync verification + auto-rollback | B1 |
| SAFE-03 | Cue integrity guard (Serato GEOB snapshot/verify, no blind cue writes) | B1 |
| SAFE-04 | Dry-run diff for every batch op + Time Machine restore | B1 |
| SAFE-05 | DJ-app-running detection, quit & sync, queued sync | V1 |
| SYNC-12 | Two-way incl. USB/player (Engine USB m.db, rekordbox export.pdb) | V1 |
| SYNC-13 | Mixxx sync (Linux) | V1 |
| SYNC-14 | Smartlists compiled to static playlists for targets that can't express them | V1 |
| LIB-13 | Universal search with query syntax (`bpm:120-128 key:8A tag:vocal`) | B1 |
| LIB-14 | Portable library / drive remap | B1 |
| PL-06 | Smartlist rules referencing other lists + limit/sort | B1 |
| PL-07 | Suggest next track | P2 |
| ANA-10 | Cue confidence + review mode + learn from manual cues | B2 |
| ANA-11 | Local ML tagging (vocal/instrumental/genre) | P2 |
| PERF-01 | 100k-track performance budgets enforced at release | B1 |
| BIZ-01 | No feature-gating of core library features | B1 |

## 5. Performance budgets (non-negotiable)
| Metric | Target |
|---|---|
| Cold start to usable table (100k tracks) | < 1.5 s |
| Search keystroke → results | < 30 ms |
| Import 50k files (tags only, SSD) | < 60 s |
| Exact-dupe scan 100k files (cached hashes) | < 3 s |
| Fuzzy tag dupe scan 100k tracks | < 10 s |
| Full analysis (BPM/key/wave) per track | < 400 ms/core |
| Memory with 100k tracks loaded | < 600 MB |

## 6. Release gates
See `docs/TESTING.md`. Tests are written/run at release, not during feature work.

## 7. Sources
- Lexicon features & manual index: https://www.lexicondj.com/features , https://www.lexicondj.com/manual
- Lexicon 1.10 highlights / changelog: https://www.lexicondj.com/blog/lexicon-1-10-0-highlights , https://discuss.lexicondj.com/t/lexicon-changelog/64
- Conversion details: https://www.lexicondj.com/guide/rekordbox-to-traktor , https://www.lexicondj.com/guide/rekordbox-to-serato
- Cue generator: https://www.lexicondj.com/manual/cue-point-generator
- dupeGuru help source (algorithms): https://github.com/arsenetar/dupeguru/tree/master/help/en
> NOTE: lexicondj.com was unreachable from the build environment when this PRD was written; Lexicon
> items come from search-indexed excerpts of those pages. Re-verify P1/P2 details against the live manual.

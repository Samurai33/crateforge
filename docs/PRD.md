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
Priority: **P0** = MVP, **P1** = v1.0 parity, **P2** = post-parity.
Source: Lexicon official features page / manual index / changelog / press (see §7).

### LIB — Library & browsing  → `features/library.md`
| ID | Feature | Pri |
|---|---|---|
| LIB-01 | Import library from any supported DJ app (see SYNC) and from folders | P0 |
| LIB-02 | Track browser: virtualized table, 40+ columns, column chooser/reorder/resize, multi-sort | P0 |
| LIB-03 | Instant search (FTS5) + column filters + saved views | P0 |
| LIB-04 | Sidebar: playlists tree (folders), smartlists, Quick Fixes, Utilities, Incoming | P0 |
| LIB-05 | Audio preview player with waveform, cue/loop markers, seek, keyboard nav | P0 |
| LIB-06 | Track inspector panel (all tags, cues, grid, file info, history) | P0 |
| LIB-07 | Watch Folders & Incoming Tracks (auto-import new files into an Incoming list) | P0 |
| LIB-08 | Missing/broken file detection + Relocate (by filename/size/hash, bulk) | P0 |
| LIB-09 | Album art: view, embed, replace, bulk fetch | P1 |
| LIB-10 | Track Timeline (visual overview of a playlist: BPM/key/energy flow, click to select) | P1 |
| LIB-11 | Statistics page (genres, BPM/key distribution, growth, file formats, most played) | P1 |
| LIB-12 | Undo/redo for all edits + action history log | P0 |

### TAG — Metadata & editing → `features/tags.md`
| ID | Feature | Pri |
|---|---|---|
| TAG-01 | Inline edit + bulk edit (multi-select, per-field set/append/replace/clear) | P0 |
| TAG-02 | Find & replace / regex across fields | P0 |
| TAG-03 | Custom Tags with categories (e.g. Vibe, Situation, Instruments), colored chips | P0 |
| TAG-04 | Map custom tags → Comment/Genre/Grouping on sync | P0 |
| TAG-05 | Find Tags & Album Art (online lookup: MusicBrainz, Discogs, Beatport, Spotify, iTunes, Deezer) with review/diff UI | P1 |
| TAG-06 | Fill missing tags (Year, Label, Genre, Energy, Popularity) in bulk | P1 |
| TAG-07 | Write tags to files (ID3v2.3/2.4, Vorbis, MP4, APE) — opt-in | P0 |
| TAG-08 | Ratings, colors, play count, "date added" preserved across apps | P0 |
| TAG-09 | Auto genre custom tag on new tracks (setting) | P2 |

### FIX — Smart Fixes / Quick Fixes → `features/smart-fixes.md`
| ID | Feature | Pri |
|---|---|---|
| FIX-01 | Smart Fixes framework: scan → preview diff → apply → undo | P0 |
| FIX-02 | Built-in fixes (see spec: ~25 fixes: remove "(Original Mix)", extract feat., fix casing, trim, URL junk, track numbers in title, artist/title swap, key notation, etc.) | P0 |
| FIX-03 | User Recipes: chain fixes + custom regex rules, save/share as JSON | P1 |
| FIX-04 | Auto-apply recipe to Incoming tracks | P1 |

### PL — Playlists & Smartlists → `features/playlists.md`
| ID | Feature | Pri |
|---|---|---|
| PL-01 | Playlists + folders, drag & drop, manual order, duplicates-in-playlist warning | P0 |
| PL-02 | Smartlists: nested AND/OR rules over any field incl. custom tags, File Missing, In-playlist, history | P0 |
| PL-03 | Smartlist Generator (wizard: build many smartlists from a template, e.g. per genre × BPM range) | P1 |
| PL-04 | Playlist tools: merge, split, intersect, export M3U8/CSV/TXT, print | P1 |
| PL-05 | Harmonic sort / energy sort of a playlist | P2 |

### ANA — Analysis & performance data → `features/analysis.md`
| ID | Feature | Pri |
|---|---|---|
| ANA-01 | Waveform generation (overview + detailed, 3-band color) cached | P0 |
| ANA-02 | BPM + beatgrid (static + dynamic/multi-segment), first downbeat detection | P0 |
| ANA-03 | Key detection (Camelot/Open Key/musical) | P0 |
| ANA-04 | Energy rating 1–10 | P1 |
| ANA-05 | Cue Point Generator: detect intro/drop/breakdown/outro/fade-out, templates with names+colors, snap to 4-bar grid | P0 |
| ANA-06 | Cue/loop editor: 16 hot cues, memory cues, loops, labels, colors | P0 |
| ANA-07 | Beatgrid editor: nudge, set downbeat, half/double, tap | P1 |
| ANA-08 | "Don't touch my grids": per-app protection of existing grids on sync | P0 |
| ANA-09 | Analysis queue: background, resumable, uses all cores, skip already analyzed | P0 |

### DD — Find Duplicates (dupeGuru-grade engine) → `features/duplicates.md`
| ID | Feature | Pri |
|---|---|---|
| DD-01 | Scan types: Exact file (hash), Audio content (fingerprint), Tags (fielded), Filename, Filename-Fields, Fields no-order | P0 |
| DD-02 | Fuzzy word matching: threshold %, word weighting, similar-words | P0 |
| DD-03 | Results grouped with a "keeper"; reprioritize by ordered criteria (bitrate, format, duration, has cues, in more playlists, date added, folder…) | P0 |
| DD-04 | Merge duplicates: keep one, **transfer playlists/cues/tags/history** to keeper, then trash/move others | P0 |
| DD-05 | Review UI: dupes-only view, delta values, filter, ignore list, A/B preview | P0 |
| DD-06 | Reference folders (never deleted), excluded folders | P1 |
| DD-07 | Duplicate check on Incoming (warn before import) | P1 |

### SYNC — Conversion & sync with DJ apps → `features/sync.md`, `formats/dj-formats.md`
| ID | App / feature | Pri |
|---|---|---|
| SYNC-01 | Rekordbox 6/7 (XML import/export; master.db read) | P0 |
| SYNC-02 | Serato DJ Pro/Lite incl. 4.0 database, crates, GEOB markers in files | P0 |
| SYNC-03 | Traktor Pro 3/4 (collection.nml) | P0 |
| SYNC-04 | Engine DJ (m.db SQLite, incl. USB drives) | P1 |
| SYNC-05 | VirtualDJ (database.xml + .vdjfolder) | P1 |
| SYNC-06 | djay Pro | P2 |
| SYNC-07 | Apple Music/iTunes XML import | P1 |
| SYNC-08 | Field mapping per target app (custom tags→comment, color maps, rating) | P0 |
| SYNC-09 | Two-way sync with diff/conflict view; "sync only changes" | P1 |
| SYNC-10 | Pre-sync safety: detect target app running, auto backup target DB | P0 |
| SYNC-11 | Cue limits & conversions (16→8 hot cues, memory→hot for Traktor, color quantization) | P0 |

### FILE — File management → `features/files.md`
| ID | Feature | Pri |
|---|---|---|
| FILE-01 | Rename files from tags (template) | P1 |
| FILE-02 | Move/organize into folder structure template | P1 |
| FILE-03 | Convert formats (FLAC/WAV/AIFF→MP3/AAC/AIFF) keeping metadata+cues, update library refs | P2 |
| FILE-04 | Trash with undo; consolidate library to one folder | P1 |

### HIST — History & stats
| ID | Feature | Pri |
|---|---|---|
| HIST-01 | Import play history from DJ apps; sessions with date/location/rating/notes | P1 |
| HIST-02 | "Played at", "times played", "last played" columns & smartlist rules | P1 |

### ONL — Online
| ID | Feature | Pri |
|---|---|---|
| ONL-01 | Beatport/charts browser with "in library?" matching | P2 |
| ONL-02 | Streaming service track references (Beatport/Tidal/SoundCloud) in playlists | P2 |

### SYS — Platform
| ID | Feature | Pri |
|---|---|---|
| SYS-01 | Automatic local backups (rolling, before every sync/fix) + restore | P0 |
| SYS-02 | Cloud backup to user's own storage (S3/Dropbox/folder) | P2 |
| SYS-03 | Local HTTP API (localhost, token) for scripts/controllers | P1 |
| SYS-04 | Plugins (JS sandbox over Local API) | P2 |
| SYS-05 | Settings, keyboard shortcuts editor, command palette | P0 |
| SYS-06 | Auto-update (Tauri updater), crash reporting opt-in | P1 |
| SYS-07 | Mobile companion | P2 (out of scope v1) |

### SAFE / community-driven additions → `docs/COMMUNITY.md` (full evidence + rationale)
| ID | Feature | Pri |
|---|---|---|
| SAFE-01 | Non-destructive sync by default (merge, never delete without explicit tick) | P0 |
| SAFE-02 | Post-sync verification + auto-rollback | P0 |
| SAFE-03 | Cue integrity guard (Serato GEOB snapshot/verify, no blind cue writes) | P0 |
| SAFE-04 | Dry-run diff for every batch op + Time Machine restore | P0 |
| SAFE-05 | DJ-app-running detection, quit & sync, queued sync | P1 |
| SYNC-12 | Two-way incl. USB/player (Engine USB m.db, rekordbox export.pdb) | P1 |
| SYNC-13 | Mixxx sync (Linux) | P1 |
| SYNC-14 | Smartlists compiled to static playlists for targets that can't express them | P1 |
| LIB-13 | Universal search with query syntax (`bpm:120-128 key:8A tag:vocal`) | P0 |
| LIB-14 | Portable library / drive remap | P0 |
| PL-06 | Smartlist rules referencing other lists + limit/sort | P0 |
| PL-07 | Suggest next track | P2 |
| ANA-10 | Cue confidence + review mode + learn from manual cues | P1 |
| ANA-11 | Local ML tagging (vocal/instrumental/genre) | P2 |
| PERF-01 | 100k-track performance budgets enforced at release | P0 |
| BIZ-01 | No feature-gating of core library features | P0 |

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

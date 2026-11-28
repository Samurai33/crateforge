# Roadmap — ordered work queue

Rules for Claude: take the **first unchecked task**, read only the spec it links, implement, `cargo check`
+ `pnpm typecheck`, tick the box, commit `feat(<scope>): <task> (Refs: <ID>)`. One task = one commit.
"Done when" is the acceptance check — verify it by reasoning/compile, not by writing tests.

## M0 — Skeleton (day 1)
- [ ] **T000** Spike (throwaway branch `spike/webview-perf`): Tauri window with RAC Table + Virtualizer and TanStack Virtual variant, 100k fake rows, 20 columns, plus canvas waveform scrolling. Measure fps/input latency on WKWebView, WebView2, WebKitGTK. Write results + choice in ADR-0004 "Spike results". *Done when* ADR updated (fallback per ADR-0001 if it fails).
- [ ] **T001** Scaffold Tauri 2 + React 19 + Vite + TS strict + Tailwind v4 + React Aria Components + Biome + i18next; Cargo workspace with empty crates; all config from QUALITY.md (workspace lints, rust-toolchain, rustfmt, deny.toml, tsconfig, biome.json) and `pnpm check` script. *Done when* `pnpm tauri dev` opens a window and `pnpm check` passes with zero warnings.
- [ ] **T001b** Security baseline from SECURITY.md §2: CSP, isolation pattern, freezePrototype, per-window capability files, `fs_guard` module, `cfart://` protocol stub. CI workflow (QUALITY.md §CI) on 3 OSes. *Done when* CI green.
- [ ] **T002** tauri-specta wiring + `pnpm gen:bindings` script + `ApiError` type. *Done when* a `ping` command is called from UI via bindings.
- [ ] **T003** `cf-db`: open DB (pragmas), refinery migrations, schema V1 from ARCHITECTURE §2.1, writer task + reader pool.
- [ ] **T004** `cf-jobs`: JobManager, progress events, cancellation; UI global job tray (bottom bar) listening to `job://*`.
- [ ] **T005** App shell UI: sidebar (Library, Incoming, Playlists, Quick Fixes, Utilities, Sync), top search bar, main table area, right inspector, command palette (cmdk), dark theme.

## M1 — Library core (P0)
- [ ] **T010** `cf-scan` folder walk + `cf-tags` read via lofty → import job (LIB-01). *Done when* 10k files import with progress, re-import skips unchanged.
- [ ] **T011** `library_list_tracks` paginated + sort + FTS search; virtualized TanStack table with column chooser (LIB-02/03).
- [ ] **T012** Query syntax parser `cf-db::query` (LIB-13) + autocomplete.
- [ ] **T013** Inspector panel + inline/bulk edit + `edit_log` + undo/redo (TAG-01, LIB-12).
- [ ] **T014** Playlists tree CRUD + drag & drop + manual order (PL-01).
- [ ] **T015** Custom tags: categories, chips column, tag panel, smartlist field (TAG-03).
- [ ] **T016** Smartlists: rule JSON → SQL compiler, editor UI, nested groups, playlist refs, limit (PL-02/06).
- [ ] **T017** Rust audio player + waveform-less transport + keyboard shortcuts (LIB-05).
- [ ] **T018** Missing files check + Relocate + drive remap (LIB-08/14).
- [ ] **T019** Watch folders + Incoming list (LIB-07).
- [ ] **T020** Backups (SYS-01) + Time Machine restore UI (SAFE-04).

## M2 — Analysis (P0)
- [ ] **T030** Decode pipeline + analysis queue (ANA-09).
- [ ] **T031** Waveforms 3-band + canvas renderer in player/inspector (ANA-01).
- [ ] **T032** BPM + beatgrid + downbeat (ANA-02).
- [ ] **T033** Key detection + key table `cf-core::key` (ANA-03).
- [ ] **T034** Cue/loop editor on waveform, 16 hot + memory + loops (ANA-06).
- [ ] **T035** Cue Point Generator + templates + fill-empty policy (ANA-05).
- [ ] **T036** Fingerprint computation stored (for DD audio).

## M3 — Smart Fixes & Duplicates (P0)
- [ ] **T040** Fix framework + preview diff UI + apply batch (FIX-01).
- [ ] **T041** Built-in fixes table (FIX-02) — implement all P0 rows of smart-fixes.md.
- [ ] **T042** Hashing (partial + full, cached) + exact dupe scan (DD-01 exact).
- [ ] **T043** Worded matcher: tokenize, score, weighting, similar words, fields, no-order, inverted-index candidate gen (DD-01/02).
- [ ] **T044** Audio fingerprint dupe scan (DD-01 audio).
- [ ] **T045** Results UI: groups, dupes-only, delta values, filter, ignore list, A/B preview (DD-05).
- [ ] **T046** Keeper criteria editor (DD-03) + Merge action with playlist/cue/tag/history transfer (DD-04).

## M4 — Sync (P0)
- [ ] **T050** `DjAdapter` trait, Snapshot/SyncPlan types, plan diff UI, safety pipeline (backup → running check → apply → verify → rollback) (SAFE-01/02).
- [ ] **T051** Rekordbox XML import + export (SYNC-01).
- [ ] **T052** Traktor NML import + export, round-trip unknown elements (SYNC-03).
- [ ] **T053** Serato database V2 + crates read/write; Markers2/BeatGrid GEOB read/write with SAFE-03 guard (SYNC-02).
- [ ] **T054** Field mapping UI per target, custom tags → comment, color/key/rating maps, grid protection, cue policy (SYNC-08/11, ANA-08).
- [ ] **T055** Write tags to files job (TAG-07) with Serato frame guard.
- [ ] **T056** Release gate M4 → see TESTING.md (first public beta).

## M5 — Parity P1
- [ ] **T060** Engine DJ m.db adapter incl. USB drives (SYNC-04) · **T061** VirtualDJ (SYNC-05) · **T062** Apple Music XML import (SYNC-07) · **T063** Mixxx (SYNC-13)
- [ ] **T064** rekordbox master.db read + USB export.pdb read for two-way (SYNC-01 P1, SYNC-12)
- [ ] **T065** Two-way 3-way merge + conflict UI (SYNC-09)
- [ ] **T066** DJ app running detection + queue sync (SAFE-05)
- [ ] **T067** Find Tags & Album Art providers + review UI (TAG-05/06, LIB-09)
- [ ] **T068** Energy (ANA-04) · **T069** Beatgrid editor (ANA-07) · **T070** Cue confidence/review/learn (ANA-10)
- [ ] **T071** Recipes + auto on Incoming (FIX-03/04) · **T072** Smartlist Generator (PL-03) · **T073** Playlist tools (PL-04)
- [ ] **T074** Reference/excluded folders + Incoming dupe check (DD-06/07)
- [ ] **T075** History import + columns (HIST-01/02) · **T076** Track Timeline (LIB-10) · **T077** Stats (LIB-11)
- [ ] **T078** Rename/organize/trash files (FILE-01/02/04) · **T079** Local API (SYS-03) · **T080** Updater (SYS-06)
- [ ] **T081** Release gate v1.0

## M6 — P2 backlog
djay Pro · Convert formats · Beatport charts · streaming refs · cloud BYO backup · plugins · harmonic sort & suggest next · ML tagging · mobile.

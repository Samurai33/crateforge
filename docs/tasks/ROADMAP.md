# Roadmap — milestones & epics

Source of truth for *what* ships *when* (ADR-0005). Each milestone = a GitHub milestone; each epic = a GitHub
issue labeled `epic` + one branch `feat/<slug>` + one squash-merged PR. Tasks inside an epic are commits.
Workflow: `docs/TEAM.md`. Run `/next` to pick the next open epic task.

---
## M0 — Foundation
**Exit criteria**: `pnpm tauri dev` opens the shell on mac/win/linux; CI green with zero warnings on 3 OS;
capabilities/CSP baseline reviewed; grid scrolls 100k rows ≥ 58 fps in CI Chromium & WebKitGTK; security + UX reviewers: no blocking findings.

- [x] **E01** (#3, PR #28) **Workspace & zero-warning toolchain** — Tauri 2 + React 19 + Vite + TS strict + Tailwind v4 + RAC + Biome + i18next; Cargo workspace with all crates (empty); QUALITY.md config (workspace lints, toolchain, rustfmt, deny.toml, tsconfig, biome.json); `pnpm check`; tauri-specta bindings + `ApiError`; CI matrix (macos-15, windows-2022, ubuntu-24.04).
- [x] **E02** (#4, PR #29) **Security baseline** — SECURITY.md §2 in config (CSP incl. `style-src-attr`, isolation, freezePrototype, per-window capabilities, no generic plugins); `fs_guard`; `cfart://` protocol; keychain wrapper; `cargo deny` in CI.
- [x] **E03** (#5, PR #30) **Data & jobs core** — `cf-db` (pragmas, user_version migrations, schema V1, mutex writer + read pool, repositories), `cf-jobs` (manager, progress events, cancel, write lock, auto-backup hook), `edit_log` batch API + undo/redo commands.
- [x] **E04** (#6) **App shell & the Grid** — layout (sidebar Tree, toolbar, main, inspector, player bar, job tray), command palette, shortcuts registry, tokens + dark/light/high-contrast, en/pt-BR; **`src/components/grid/`** (TanStack Virtual + headless Table + APG keyboard/selection/announcements, windowed data source with LRU) — per ADR-0004. (Part 2: grid perf bench in CI, column virtualization, fling placeholders, sort indexes + deferred-join paging, 200 % zoom, type-ahead, visible status. Still open for the E12 gate: ~~the first green macOS/WebKitGTK `grid-perf` run~~ (real M2: 60 fps / p95 18 ms / fling 60, ADR-0004), the VoiceOver + NVDA pass, and cold pages of multi-column sorts / sorted playlists (50–150 ms, budget 30 ms).)

## Beta 1 — Library, Clean & Convert
**Exit criteria**: a real 50k-track Rekordbox library imports in < 60 s, is searchable < 30 ms, cleaned with Smart Fixes,
de-duplicated with merge (playlists intact), and exported back to Rekordbox XML, Traktor NML and Serato (crates + smart crates); round-trip fixtures
identical; no data-loss path (verify + rollback proven); release gate 1–9 passed; signed beta builds mac + win.

- [x] **E05** (#7) **Library import & files** — folder scan + lofty tags (LIB-01), unchanged-skip, missing files + relocate + drive remap (LIB-08/14), album art cache (read), Rust player (cpal+symphonia) + overview waveform (LIB-05, ANA-01 overview only).
- [x] **E06** (#8) **Browse & edit** — paged `library_list_tracks`, FTS + query syntax + autocomplete (LIB-02/03/13), inspector (LIB-06), inline + bulk edit + find/replace (TAG-01/02), custom tags + categories (TAG-03), ratings/colors.
- [x] **E07** (#9) **Playlists & smartlists** — tree CRUD + DnD + keyboard alternatives (PL-01), smartlist rules → SQL incl. nested groups, playlist refs, limit (PL-02/06), "Recently deleted", starter smartlists + rule chips (PL-08), tree search + send-to-new-playlist + duplicate as playlist (PL-09), save search as smartlist (PL-11), repeated entries with skip/add prompt (PL-13).
- [x] **E08** (#10) **Smart Fixes** — framework + preview diff + batch apply/undo (FIX-01), all built-in P0 fixes (FIX-02), Quick Fixes sidebar counts, library health home page (LIB-15), genre & artist cleanup screens (FIX-05/06), more fixes + ignore list (FIX-07), edit recipes (TAG-10).
- [x] **E09** (#11) **Find Duplicates** — hashing (partial/full, cached), exact scan, worded/fields/no-order/tags matcher with inverted index + duration guard (DD-01/02), results UI (dupes-only, delta, filter, ignore list, A/B) (DD-05), keeper criteria (DD-03), **merge with playlist/cue/tag/history transfer** (DD-04), reference/excluded folders (DD-06), duplicates extras + Archive as the loser target (DD-08, LIB-16). (DD-09 "remove in rekordbox" list moved to E10: it needs the RB XML export.)
- [x] **E10** (#12) **Sync engine + Rekordbox XML + Traktor NML** — `DjAdapter`, Snapshot/SyncPlan, diff UI, safety pipeline (backup → running check → apply → verify → rollback) (SAFE-01/02/04), field mapping + cue conversion + grid protection (SYNC-08/11, ANA-08), Rekordbox XML import/export (SYNC-01) incl. the "remove in rekordbox" list after a dupe merge (DD-09), Traktor NML import/export with unknown-element round-trip (SYNC-03), Apple Music XML import (SYNC-07), first-run guide (SYS-08), Import/Sync dialogs per `features/sync.md` §9, import/sync options (SYNC-15/16), codec-aware offsets (SYNC-17), fluid grids round-trip (SYNC-19), M3U/folder import (SYNC-21), streaming references (LIB-26), target version guard + sanity checks + resolved target + analysis untouched (SAFE-06/07/09/12). (SYNC-17 per-track beatshift detection + click-track fixtures moved to E13: they need the analysis pipeline.)
- [x] **E11** (#13) **Backups & Time Machine** — rolling backups (SYS-01), restore browser, settings page (SYS-05, SYS-11), native menu bar (SYS-09), diagnostic bundle (SYS-10).
- [x] **E26** (no issue yet) **Serato (Beta 1)** — Serato 3/4/5 database + crates + smart crates + Markers2/BeatGrid **read**; crates, smart crates and database **write** through the safety pipeline (SYNC-02 B1); version guard per Serato release with fixtures for 4.x and 5.1 (SAFE-06); M4A/AAC offsets (SYNC-17); parent-crate tracks as a list (SYNC-15). In-file cue/grid writes stay in E15. (Shipped against 5.1.0.25 only: schema 203 is the one supported version, others are read-only until a 4.x fixture exists — open item for the Beta 1 gate (E12). 4.0.9 (schema 202) read verified on a real macOS library, serato.md §10.13; write on 202 still open. Measured on an M2 for E12: release app opens in ~0.9 s with 100k tracks and uses ~450 MB (app + WebKit); paging over 30 ms for Comment sort (62 ms), multi-column sorts (52–82 ms) and type-ahead (35 ms); a real 488-file import took 0.70 s (~70 s per 50k by extrapolation, budget 60 s: measure on a real 50k set). DMG builds; signing/notarization still open. Serato 5 Tempo Map read added. M4A/AAC offsets stay unmeasured and move to E13 with the click-track fixtures. Smart crate rules as smartlists are SYNC-22, V1.)
- [x] **E25** (no issue yet) **Library depth** — extra fields (LIB-17), browser extras (LIB-18), reload tags (LIB-19), broken-file scan (LIB-20), notification center with Details (LIB-25), custom tags extras (TAG-12), field provenance + locks (SAFE-08). (Tag/category drag-and-drop reorder left for E04 part 2: Move up/down ships as the keyboard path. Traktor Comment 2 ↔ `INFO RATING` still to verify on a live collection.)
- [ ] **E12** (#14) **Beta 1 release gate** — TESTING.md 1–9, fuzz targets for every B1 parser, perf fixtures 100k, signing/notarization, beta channel updater.

## Beta 2 — Analysis & full sync
**Exit criteria**: own BPM within ±0.05 of Rekordbox on 95 % of a 1k-track reference set, key agreement ≥ 80 % with
Mixed In Key-tagged set, first-downbeat correct ≥ 90 %; Serato round-trip byte-safe (GEOB verify); Engine USB
round-trip with playlist order intact; gate passed.

- [ ] **E13** (#15) **Analysis pipeline** — decode once, queue, resumable (ANA-09), detailed 3-band waveform (ANA-01), BPM + multi-segment grid + downbeat (ANA-02), key (ANA-03), energy (ANA-04), fingerprint (DD audio), SYNC-17 per-track beatshift detection + click-track offset fixtures (from E10).
- [ ] **E14** (#16) **Cues & grids** — cue/loop editor 16 hot + memory + loops (ANA-06), beatgrid editor (ANA-07), Cue Generator + templates (ANA-05), confidence + review + learn (ANA-10).
- [ ] **E15** (#17) **Serato in-file write** — Markers2/BeatGrid (GEOB) cue and grid writes with SAFE-03 snapshot/verify, write tags to files job (TAG-07). (Crates/database write moved to E26, Beta 1.)
- [ ] **E16** (#18) **Engine DJ + VirtualDJ** — Engine m.db read/write incl. USB drives & linked-list order verify (SYNC-04, SYNC-12 Engine), VirtualDJ database.xml + vdjfolder (SYNC-05).
- [ ] **E17** (#19) **Incoming automation** — watch folders (LIB-07), recipes (FIX-03/04), Incoming dupe check (DD-07), audio fingerprint dupe scan (DD-01 audio).
- [ ] **E18** (#20) **Beta 2 release gate** — accuracy reference sets, fuzz new parsers, full gate.

## v1.0 — Lexicon parity
**Exit criteria**: every PRD row tagged V1 shipped; parity checklist vs Lexicon manual signed off; gate passed; stable channel.

- [ ] **E19** (#21) **Rekordbox deep** — master.db read, USB export.pdb + ANLZ read (two-way, SYNC-12), DJ-app-running detection + queued sync (SAFE-05), direct master.db write (decision gate: ToS/legal review first).
- [ ] **E20** (#22) **Two-way sync** — 3-way merge with `last_synced_hash`, conflict UI (SYNC-09), smartlists compiled for targets (SYNC-14), history import (HIST-01/02).
- [ ] **E21** (#23) **Online & metadata** — Find Tags & Album Art providers + review UI (TAG-05/06, LIB-09 bulk), keychain-stored tokens.
- [ ] **E22** (#24) **Insights & set prep** — Track Timeline (LIB-10), Stats (LIB-11), Smartlist Generator (PL-03), playlist tools (PL-04).
- [ ] **E23** (#25) **Files & platform** — rename/organize/trash (FILE-01/02/04), Local API with token + Host check (SYS-03), Mixxx adapter (SYNC-13), stable updater + signed installers (SYS-06).
- [ ] **E24** (#26) **v1.0 release gate**.

## Post-1.0 backlog
djay Pro · format conversion · Beatport charts · streaming refs · BYO cloud backup · plugins · harmonic sort & suggest next · ML tagging · mobile.

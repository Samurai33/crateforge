# ADR-0005: Release plan — ship value early, push the risky DSP later

**Status**: accepted · 2026-11-28

## Context
The original P0 list was the whole Lexicon core at once: 3 DJ formats with writes (incl. Serato in-file GEOB),
own BPM/key/beatgrid/cue DSP, fingerprinting, dupes, smart fixes. That is ~6 months before any user touches it,
and the two highest-risk areas (in-house DSP accuracy, Serato in-file writes) would block everything else.

Key observation: **most DJs already have BPM, key, grids and cues analyzed in their DJ app.** What they pay
Lexicon for first is *convert, clean, de-duplicate, organize — without losing data* (COMMUNITY.md #1–4, #14).

## Decision — three releases, each a GitHub milestone with exit criteria
| Release | Theme | Contains | Excludes (moved later) |
|---|---|---|---|
| **M0 Foundation** | Skeleton that is secure & clean from commit 1 | Workspace, zero-warning config, CI ×3 OS, Tauri hardening, DB + migrations, jobs, app shell, the APG grid | — |
| **Beta 1 — Library, Clean & Convert** | "Import everything, fix it, export it, never lose anything" | Import Rekordbox XML / Traktor NML / Serato DB (read) / Apple Music XML / folders; universal search; playlists + smartlists + custom tags; inline/bulk edit + undo; Smart Fixes; **Find Duplicates (exact + tags/filename fuzzy) + safe merge**; player with overview waveform; missing-files relocate; backups/Time Machine; **export Rekordbox XML + Traktor NML** with full safety pipeline; field mapping | Own BPM/key/grid DSP, cue generator, Serato/Engine **writes**, audio-fingerprint dupes, writing tags to files |
| **Beta 2 — Analysis & full sync** | "Do what the DJ app does, better" | Own analysis (BPM/grid/downbeat, key, energy), cue generator + review/learn, beatgrid & cue editors, fingerprint dupes, **Serato write (GEOB + SAFE-03)**, **Engine DJ read/write incl. USB**, VirtualDJ, write tags to files, watch folders + recipes on Incoming | rekordbox master.db write, Mixxx, djay |
| **v1.0 — Lexicon parity** | Parity + community asks | rekordbox master.db + USB export.pdb (two-way), two-way 3-way merge, Mixxx, Find Tags online, history, timeline, stats, smartlist generator, file rename/organize, Local API, updater, signed installers | P2 backlog |

## Amendment 2026-12-01 — Lexicon onboarding/dashboard review
A side-by-side with Lexicon's first-run, dashboard, Import and Sync screens added five Beta 1 items (no
account or sign-up — we stay local-first, PRD §3):
- **SYS-09** native menu bar (required by UX.md §3, missed in E04) → E11.
- **PL-08** starter smartlists + rule summary chips → E07.
- **SYS-08** first-run guide (language, source DJ app → matching import) → E10, once importers exist.
- **LIB-15** library health home page → E08, next to the Quick Fixes counts.
- Import/Sync dialog patterns (counts before running, last sync, Mod+Enter on the primary button, dismissible
  explainer, actionable "open and close <app> first" errors) → E10, recorded in `features/sync.md` §9.

## Consequences
- Beta 1 relies on analysis data imported from DJ apps; tracks imported from plain folders show "not analyzed"
  (still fully manageable). This is explicit in onboarding.
- Each milestone ends with the release gate (TESTING.md) — tests are written there, not before.
- Priorities in PRD are re-tagged with the release that ships them (B1/B2/V1/P2).

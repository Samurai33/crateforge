# ADR-0002: Non-destructive, verified sync

**Status**: accepted · 2026-11-28

## Context
Top community complaints about Lexicon are data loss: Full Sync deleting tracks/playlists, playlists re-ordered on Engine, cues erased (docs/COMMUNITY.md #1–4).

## Decision
- Default sync mode = Merge (never deletes). Mirror is opt-in with typed confirmation.
- Every apply: backup → plan diff → apply atomically → re-read & verify → rollback on mismatch.
- Internal model keeps hot vs memory cues separate always; cue writes only on change; Serato in-file frames snapshotted and verified around any tag write.

## Consequences
Sync is ~2× slower (re-read for verify). Accepted: trust > speed for this one operation.

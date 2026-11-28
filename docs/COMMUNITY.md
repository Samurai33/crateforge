# Community pain points → our answers

What DJs complain about (Lexicon forum, Engine DJ community, Trustpilot/App Store reviews, guides).
Each pain gets a feature ID that is **in scope**. Severity: 🔴 data loss · 🟠 trust/time · 🟡 wish.

| # | Pain (evidence) | Sev | Our answer (feature) | ID | Pri |
|---|---|---|---|---|---|
| 1 | **Full Sync deletes** every track/playlist in the DJ app that isn't in Lexicon (Lexicon manual); "free conversion completely overwrites any existing library" (review) | 🔴 | **Non-destructive sync by default**: merge mode never deletes; deletions only listed in a dry-run diff and require explicit tick. "Mirror" mode exists but is opt-in with a red confirm | SAFE-01 | P0 |
| 2 | Playlists **re-sorted / tracks vanish** after Engine sync; playlists disappear after export (Engine community, Lexicon forum) | 🔴 | **Post-sync verification**: re-read target DB after writing and diff against intent (track counts, playlist order, cue counts). Report + auto-rollback from backup on mismatch | SAFE-02 | P0 |
| 3 | **Cues corrupted**: memory cues merged into hot cues, auto cues added on top of existing ones, a year tool **erased all Serato cue points** (forum, Trustpilot) | 🔴 | **Cue integrity guard**: cues are only written when changed; Serato GEOB frames snapshotted before any tag write and re-verified after; generator never touches tracks with existing cues unless "overwrite" is chosen per run; memory/hot kept separate internally always | SAFE-03 | P0 |
| 4 | "It completely messed up my library" (review) | 🔴 | **Dry-run everything + global undo + Time Machine**: every batch op shows a diff first; `edit_log` undo for DB; snapshot browser to restore library at any backup point | SAFE-04 | P0 |
| 5 | Must **close the DJ app** before sync; rekordboxAgent keeps running in tray (guide) | 🟠 | Detect processes (incl. `rekordboxAgent`), one-click "quit & sync", or **queue sync** to run automatically when the app closes | SAFE-05 | P1 |
| 6 | **Can't pull changes back** from the player/USB (Engine community) | 🟠 | **Two-way sync incl. USB**: read Engine USB `m.db` and rekordbox USB export (`export.pdb`) to import cues/history done on CDJs/players | SYNC-12 | P1 |
| 7 | Slow first analysis / crashes on big libraries (reviews, App Store) | 🟠 | Rust core + perf budgets (PRD §5), resumable analysis queue, incremental scans, 100k-track CI fixture at release gate | PERF-01 | P0 |
| 8 | Useful features locked behind top tier; complicated pricing (reviews) | 🟠 | Product decision: all library/sync/dedupe/fix features in base; only online services (tag lookup quota, cloud) may be paid. Feature flags in `cf-core::plan` | BIZ-01 | P0 |
| 9 | **"Search all fields"** (forum, high engagement) | 🟡 | Universal search across every field incl. custom tags, comments, file path + query syntax `bpm:120-128 key:8A,9A tag:vocal -genre:house rating>=4` | LIB-13 | P0 |
| 10 | **Smart crate rules based on previous rule** (forum, top thread) | 🟡 | Smartlist rules can reference other playlists/smartlists (`in`, `not in`), plus `limit N by <field>` and rule groups evaluated in order | PL-06 | P0 |
| 11 | **Linux version** (forum, most viewed) | 🟡 | Tauri ships Linux for free + **Mixxx sync** (Linux's DJ app, SQLite `mixxxdb.sqlite`) | SYNC-13 | P1 |
| 12 | Auto cue generator "not close to manual accuracy" (reviews) | 🟠 | Phrase detection with **confidence score per cue**, review mode (accept/reject with keys), per-genre templates, **learn offsets from user's manual cues** | ANA-10 | P1 |
| 13 | Edits made in DJ software don't reach file tags (guides) | 🟠 | Import changes from every app, then optional "write tags to files" with diff | SYNC-09 / TAG-07 | P0 |
| 14 | Duplicates: "not sure which copy has the right metadata"; deleting wrong copy breaks playlists (guides) | 🔴 | Merge keeps best metadata from all copies + re-points playlists/cues/history (duplicates.md §6) | DD-04 | P0 |
| 15 | Rekordbox→Traktor smart playlists don't convert (Lexicon guide) | 🟡 | Our smartlists compile to static playlists per target when target can't express the rule; marked "(smart)" and refreshed each sync | SYNC-14 | P1 |
| 16 | Cloud storage caps (6 TB, 300 MB/file) (competitor) | 🟡 | BYO storage backup (S3-compatible / Dropbox / any folder), no caps | SYS-02 | P2 |
| 17 | Missing files after moving drives (universal) | 🟠 | Relocate by filename+size+partial hash across chosen roots; drive-letter / volume-name remap; portable library mode with relative paths per drive | LIB-08 / LIB-14 | P0 |
| 18 | Set prep: harmonic & energy flow, next-track suggestions (2026 guides) | 🟡 | Track Timeline + "suggest next" (Camelot compatible ±1, BPM ±6 %, energy ±1, shared custom tags, not played in last N sessions) | LIB-10 / PL-07 | P2 |
| 19 | Phrase/vocal tagging, AI tagging (2026 guides) | 🟡 | Local ML (ONNX, optional download): vocal presence, instrumental, genre suggestions → custom tags | ANA-11 | P2 |

## Design principles derived from this
1. **Never lose user data.** Backup before every write, verify after, rollback on mismatch.
2. **Preview, then apply.** Every bulk op = diff screen.
3. **Explain decisions.** Dupe keeper "why", cue confidence, sync diff reasons.
4. **Fast at 100k.** Performance is a feature (most reviews mention speed).

## Sources
- Lexicon forum ideas: https://discuss.lexicondj.com/c/lexicon/ideas/8 · top: https://discuss.lexicondj.com/top
- Engine sync issues: https://community.enginedj.com/t/what-are-your-experiences-with-lexicon-and-does-syncing-work-well-in-all-directions/43622 , https://discuss.lexicondj.com/t/lexicon-doesnt-recognize-playlists-and-engine-os-database-lost-playlists/2786
- Reviews: https://www.trustpilot.com/review/rekord.cloud , https://apps.apple.com/us/app/lexicon-dj/id1673390469
- Manual (Full Sync warning): https://www.lexicondj.com/manual/all
- Duplicates/metadata guides: https://vibesdj.io/learn/techniques/how-to-find-duplicate-songs-in-your-library , https://cadencedj.com/guides/rekordbox-vs-serato-library-management
- Competitor comparison (biased): https://www.mixo.dj/mixo-vs-lexicon

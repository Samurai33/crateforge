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
| 20 | **DJ-app updates change the DB format** and break converters (Serato 4 crates vanished, Serato 5.1 smart crates, Engine 4.2 ids) — worst 2026 data-loss events (Lexicon forum) | 🔴 | **Target version guard**: detect app + DB schema version; unknown version → read-only with a warning; published compatibility matrix per adapter | SAFE-06 | B1 |
| 21 | Forced auto-update **crashed the app on launch** or broke plugins, no rollback, night before gigs (Lexicon forum, Jun 2026) | 🔴 | Updates never forced; previous build kept with one-click rollback; "freeze before a gig" switch; stable channel | SAFE-11 | V1 |
| 22 | **Grids/cues half a beat off** for M4A/AAC in Serato; MP3 decoder offsets and OneLibrary drift persist (Lexicon, Algoriddim forums) | 🔴 | Offset table per app × codec × encoder (not MP3 only), per-track beatshift detection, click-track fixtures | SYNC-17 | B1 |
| 23 | Header metadata wrong → Engine plays at **50 % speed**; lost tempo markers show 120 BPM (Lexicon forum) | 🔴 | Sample rate/duration verified by the decoder; pre-export sanity checks (BPM range, sample rate, grid present) block bad exports | SAFE-07 | B1 |
| 24 | Target app **re-analyzes after sync** and overwrites BPM/grid/key; new tracks without waveforms (djay, Rekordbox, Engine) | 🟠 | Write complete analysis data and the analyzed/locked flags; the diff says which fields the target will recompute | SYNC-18 | B2 |
| 25 | **"Don't overwrite" ignored**: analysis replaced Mixed In Key BPMs; users want lockable tags (Lexicon forum, Trustpilot) | 🔴 | Per-field provenance (user / MIK / analyzer / import / lookup) and locks stored in the DB and enforced by every writer, not just the UI | SAFE-08 | B1 |
| 26 | USB sync **kept the old audio** when a file changed but kept its name; a damaged device row crashed rekordbox (Lexicon forum, Nov 2026) | 🔴 | Incremental copy by size + mtime + partial hash; skipped copies reported; device rows regenerated, never carried forward | SAFE-10 | V1 |
| 27 | **"Track not found" on players**: trailing spaces in path parts, exFAT/FAT32 per player model (Engine, Lexicon forums) | 🔴 | USB export preflight: sanitize path components, check filesystem vs target player, path length/characters, file presence | SAFE-10 | V1 |
| 28 | Sync wrote to the **wrong collection.nml** (OneDrive-redirected Documents, several Traktor versions) | 🟠 | Show the resolved target DB path, app version and last-modified time before syncing; warn on several installs or cloud-synced folders | SAFE-09 | B1 |
| 29 | Stale source DB entries re-import as missing; **ghost playlists** left in Engine (Lexicon, Engine forums) | 🟠 | Import lists orphan entries separately (skip by default); ghost rows appear in the target-cleanup diff | SYNC-15 | B1 |
| 30 | **Repeated tracks in a playlist** (silent separators) silently removed, again on resync (Lexicon forum, 2022→2026) | 🟡 | Repeats allowed; adding a track already present asks skip/add; never dedupe silently on import or sync | PL-13 | B1 |
| 31 | **Cue/track colors drift** between apps; users want fixed per-slot cue colors and names (Lexicon forum) | 🟠 | Exact target palette RGB, user color map, cue color/name templates per slot | SYNC-16 | B1 |
| 32 | Smartlists still break per target (empty smart crates, rules wrongly flagged compatible, empty Engine parent folders) | 🟠 | Per-target rule-compatibility checker tested on fixtures; verify track counts after sync; native vs static per smartlist | SYNC-14 | V1 |
| 33 | **Streaming tracks** (SoundCloud, Beatport, Tidal) in DJ libraries lose grids/cues on export | 🟠 | Library keeps streaming entries (no local file) losslessly from B1 — schema decision now (`track.path NOT NULL`) | LIB-26 | B1 |
| 34 | **Fluid/variable grids lost** on sync (VirtualDJ 2026, djay); Engine drops end-of-track tempo markers | 🟠 | Round-trip multi-segment tempo maps in the B1 adapters, before our own analyzer; edge-case fixtures | SYNC-19 | B1 |
| 35 | Conversion-only free tier; editing/smartlists/dupes/cues paid; **expiry locks editing**; account mandatory (press, Trustpilot) | 🟠 | No account, no expiry lock; library always editable and exportable (reinforces #8) | BIZ-01 | B1 |
| 36 | FLAC library but older players need WAV/AIFF: **transcode only for USB export** (Lexicon forum) | 🟡 | Device export profiles with lossless on-the-fly transcode, cues kept aligned | SYNC-20 | V1 |
| 37 | Smart fix misses **Mixed In Key prefixes** ("1A - 128 - …"), keys in brackets, catalog numbers | 🟡 | Built-in fixes for MIK key/BPM/energy prefixes and catalog numbers | FIX-07 | B1 |
| 38 | Rekordbox sync occasionally **wiped analysis/waveforms**; cause never found (Lexicon forum) | 🔴 | Target analysis blobs untouched unless the diff says so; identity by app link + hash, not path alone | SAFE-12 | B1 |
| 39 | Bug threads stall waiting for DB uploads, then auto-close (Lexicon forum pattern) | 🟡 | One-click local diagnostic bundle (target snapshots, plan, logs; paths redacted), sent only by the user | SYS-10 | B1 |
| 40 | **Rekordbox XML can't delete**: dupe cleanup round-trips leave every duplicate in rekordbox | 🟠 | After a merge, the RB XML export lists "remove these in rekordbox" until direct DB write exists | DD-09 | B1 |
| 41 | Online tag/art lookups "hit or miss", overwrite by default, wrong release (Algoriddim, MusicBrainz forums) | 🟠 | Accept per field; never overwrite filled fields by default; confidence + source per suggestion | TAG-05 | V1 |
| 42 | Mobile app crashes ~1.5k tracks; fluid analysis slow (App Store 2.8/5, forum) | 🟡 | Mobile stays out until desktop meets perf budgets; measure multi-segment analysis in PERF fixtures (reinforces #7) | PERF-01 | B2 |
| 43 | Lexicon's pricing page now lists Linux builds (unverified) — Linux alone stops being our edge (changes #11) | 🟡 | Keep the edge through Mixxx sync and offline, no-account operation | SYNC-13 | V1 |

> Rows 20–43 added 2026-12-01 from discuss.lexicondj.com, the Engine DJ and Algoriddim forums, App Store and press
> (2025–2026). Sources per row: `docs/research/community-2026-12.md`. Reddit coverage is indirect.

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

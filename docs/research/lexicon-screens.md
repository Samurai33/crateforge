# Lexicon screen notes (parity review)

Screenshots the Tech Lead shares of Lexicon DJ, written down as observations so each one is reviewed when the
epic it belongs to starts. Clean room (ADR-0003): we note *what* a screen does and how it feels, never copy
text, art or layout one to one. Each row says where it lands and what we do differently.

Status: **todo** = not reviewed against our build yet · **planned** = in ROADMAP · **done** · **skip** = we
deliberately don't do it.

## 2026-12-01 — first-run, dashboard, Import/Sync, settings

| # | Screen | What it shows | Ours | Lands in | Status |
|---|---|---|---|---|---|
| 1 | Login | Email + password, "forgot password", "create account", language picker top-right | No account at all: local-first (PRD §3). Keep the language picker idea for first run | SYS-08 · E10 | skip (account) / planned (language) |
| 2 | Create account, 4 steps | Email, name, country, password rules, terms checkbox; step indicator "1 of 4" | No account | — | skip |
| 3 | "Where did you hear about us?" | Grid of sources (Google, YouTube, Reddit, AI…) | No telemetry/marketing questions (SECURITY.md privacy) | — | skip |
| 4 | "What kind of DJ are you?" | Club, mobile/wedding, radio, bedroom, festival, other; icon cards | Could tune defaults (e.g. smartlist templates) without sending anything anywhere; low value | — | skip for B1 |
| 5 | "What brings you here?" | Convert my library vs. get my library in shape — "only decides how we show you around" | First-run guide: two paths (convert → import + sync; organize → health page + Quick Fixes) | SYS-08 · E10 | planned |
| 6 | Email verification | Waiting screen, browser confirmation page | No account | — | skip |
| 7 | Dashboard (home) | Library health panel, tips ("Next tip"), tutorials row, community mix, mix/library trends from other users, upgrade, DeckConnect, community links | Library health home with fix actions (LIB-15). No trends from other users (privacy). Tips: maybe a dismissible tip strip | LIB-15 · E08 | planned |
| 8 | Top-left mini player | Quantize / Active Loops toggles, transport, big play + CUE, app logo | We have a player bar at the bottom (LIB-05); compare density when ANA-06 cues land | E14 | todo |
| 9 | Sidebar | Dashboard, Tracks, Quick Fixes, Custom Tags, Track Matcher, Ghost Curator, History, Charts, Store Links, Statistics; bottom: Search, Help, Notifications, Show Playlists, Import, Mobile App, big "Sync to DJ app" button; locks on paid items | No locks (BIZ-01). Consider a persistent primary "Sync" action at the bottom of the sidebar. Research what "Track Matcher" and "Ghost Curator" do | E10 (sync button) | todo |
| 10 | Native menu bar | Lexicon DJ, File, Edit, Utility, View, Go, Backup, Help | Required by UX.md §3, missing | SYS-09 · E11 | planned |
| 11 | Onboarding: "biggest headache?" | Numbered options: disorganized, messy titles/tags, duplicates, no system for new tracks | Each answer can point at the matching tool (Quick Fixes, Duplicates, Incoming) in our first-run guide | SYS-08 · E10 | planned |
| 12 | Onboarding: "your library organizes itself" | Shows existing playlists, then smartlist examples with rule chips (genre tag + rating = 5, harmonically compatible, date added, play count) and an "Optimize library" button | Starter smartlists + rule chips | PL-08 · E07 | planned |
| 13 | Onboarding: getting started video | Embedded YouTube tutorial | Help links open in the system browser; no embedded remote content (CSP) | — | skip (embed) |
| 14 | Onboarding: "which DJ app are you importing from?" | Rekordbox, Serato, Traktor, VirtualDJ, Engine DJ, djay Pro, iTunes/Apple Music, none | Same picker → our importer for that app | SYS-08 · E10 | planned |
| 15 | Import dialog | Tabs Sync / Import / Mobile; dismissible explainer ("keep Merge on and nothing is deleted"); source picker with app icon and version ("Serato DJ Pro 4 & 5"); error "open and close Serato to create a database"; counts of playlists/tracks; "Start import" with Ctrl+Enter shown | Same patterns, recorded in `features/sync.md` §9 | E10 | planned |
| 16 | Sync dialog | One-way explainer (Lexicon → DJ app; use Import for the other way) + video link; target picker; counts; "Last sync: never"; Ctrl+Enter | We go two-way with diff (SYNC-09), plan preview + verify (SAFE). Keep counts + last sync + shortcut on button | E10 / E20 | planned |
| 17 | Mobile app tab | iOS/Android companion: cues, grids, tags, playlists on the go | SYS-07, post-1.0 | P2 | skip for now |
| 18 | Settings → Plans & pricing | Settings sections: General, Shortcuts (locked), Integrations, Local API (locked), Account, Plans & Pricing, Billing, Cloud storage. Free / Essential / Ultimate tiers; editing tracks and playlists is paid | No tiers, no locks (BIZ-01): shortcut editor (SYS-05) and Local API (SYS-03) are free. Use the section list as a checklist for our settings page (General, Shortcuts, Integrations, Local API, Backups) | SYS-05 · E11 | planned (sections) / skip (pricing) |

### Takeaways so far
- Our clearest edges: no account, no gating, two-way sync with preview/verify, privacy.
- Their clearest edges to match: guided first run that routes to the right import, a health home page, smartlist
  templates, a native menu bar, and dialogs that show counts and shortcuts before acting.

## 2026-12-01 — public manual review (lexicondj.com/manual)

### Playlists & smartlists (E07, applied now)
| Behavior in Lexicon | Ours | Status |
|---|---|---|
| Rules: any / all, plus OR links inside "all" | Nested AND/OR groups (a superset) | done |
| Regex rule (with case flag; long patterns match nothing) | `matches` op: `regex` crate (linear time), case-insensitive, pattern ≤ 500 chars, compiled-size cap | planned (E07) |
| Date rules "this week / month / year" (no date needed, roll over by themselves) | Same three ops, local calendar | planned (E07) |
| File name field separate from location | `file_name` field | planned (E07) |
| A smartlist without rules is empty | Same (we matched everything before) | planned (E07) |
| "Duplicate as playlist" (static copy of a smartlist) | Same | planned (E07) |
| Duplicating a smartlist opens its editor | Same | planned (E07 UI) |
| Tracks can't be removed from a smartlist (Delete greyed out) | Same | planned (E07 UI) |
| Reorder by drag only for one normal playlist, sorted by #, no filters | Same rule (manual order = no sort, no search); keyboard alternative too | planned (E07 UI) |
| Delete key removes from playlist; deleting a playlist shows a notice with Undo | Delete removes entries (undoable); deleted lists go to Recently deleted + Undo | planned (E07 UI) |
| Search box above the playlist tree | Same | planned (E07 UI) |
| "Send to → New playlist" from the selection | Same | planned (E07 UI) |
| Selected tracks: count shown next to each playlist containing them | Later (needs a per-selection query) | todo |
| Recency filter on the tree (new/used 24h/7d/session) | Later | todo |
| Favorite playlists (quick drop targets) | Later | todo |
| Save track-browser filters as a smartlist | Our search syntax → rules converter | todo (E07 stretch / E08) |
| Smartlist cache refreshed at most every 30 s | Ours is live SQL on every query (no stale lists); keep within PERF budgets | better |
| Per-DJ-app compatibility badges in the smartlist editor | Needs the sync adapters' capabilities (SYNC-14) | todo (E10/E20) |
| Drop a folder or M3U(8) on the tree → playlists mirroring the folder structure | Import feature | todo (E10, m3u import) |

### Manual topics missing from our PRD (review with the matching epic)
| Topic | Note | Likely home |
|---|---|---|
| Import/Sync Pioneer USB "OneLibrary" | New Pioneer device library, next to export.pdb (SYNC-12) | V1 (E19) |
| Import .m3u playlists; Sync to Apple Music | We only import Apple Music XML; m3u is export-only | E10 |
| Key conversion settings | Part of field mapping (SYNC-08)? check | E10 |
| Archive (hide tracks without deleting) | Not in PRD | todo |
| Artist cleanup / Genre cleanup | Bulk normalize artist and genre values | E08 (FIX-02) |
| Find broken tracks / Find unused files | Corrupt files; files in music folders not in the library | E08/E09 or V1 |
| Smart Fixes list (12 fixes) | Compare with our FIX-02 list | E08 |
| Music player queue, beat jump | Not in PRD | E14 |
| Playlist tools: cross reference, prefix playlists, rewrite order | Beyond PL-04 | V1 (E22) |
| Playlist occurrence (in how many playlists) | Inspector Playlists tab shows names; add a count column | todo |
| Beatshift fixer | Fixes grid offsets between apps (MP3 decoder offsets) — matters for sync | E10/E15 |
| Track Matcher, Track Discovery, Ghost Curator, Sidepanel, Share | Read their pages before deciding | todo |
| Stream Deck, Import tags from CSV, Multiple libraries | Not in PRD | todo |
| Streaming tracks / transfer to local, Charts, Beatport, Store links, Cloud storage, Mobile app, DeckConnect | Online / P2 / paid hardware link | P2 |

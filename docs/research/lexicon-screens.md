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

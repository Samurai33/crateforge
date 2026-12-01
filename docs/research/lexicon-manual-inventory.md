# Lexicon manual inventory vs our PRD (2026-12-01)

Source: lexicondj.com/manual (all topics), summarized in our own words (clean room, ADR-0003). "Rel" = release we
suggest for missing/partial rows. Feeds the PRD update of the same date (§4 "Parity additions").

| Lexicon feature | What it does | Our ID(s) | Coverage | Rel |
|---|---|---|---|---|
| **Dashboard / shell** |||||
| Needs-attention panel | "Fix now" (missing files, overdue backup) vs "suggestions" (analysis, cues, smart fixes, empty playlists, 40+ genres); snooze/dismiss | LIB-15 | partial: no snooze/dismiss | B1 |
| Library health stats | Counts, added this week, healthy tracks, last backup (age-colored), last sync | LIB-11/15 | partial | B1 |
| Trends, featured mix, tutorials, community | Online charts from other users' libraries | — | skip (privacy) | — |
| Native menu bar | File/Edit/Go/Utility/View/Backup/Help | SYS-09 | planned | B1 |
| Notification center with Undo + Details | Each bulk action posts undo + "what changed" | LIB-12 | partial: no Details view | B1 |
| Running tasks + cancel | Background jobs, cancel | job tray | covered | — |
| Help bot, What's New, release notes | Support bot; release notes | — | release notes only | V1 |
| **Import** |||||
| Full or Playlist import | Everything or chosen playlists | sync.md | partial: no playlist-only | B1 |
| Merge on/off | Merge vs replace | sync.md | covered (merge only, safer) | — |
| Import only chosen fields | Update ticked fields when merging | — | missing | B1 |
| Import history / last played | Play sessions; last played only moves forward | HIST-01/02 | covered | — |
| Backup before import | Auto snapshot | SYS-01 | covered | — |
| Rekordbox 6/7 DB import | master.db; hot/memory/both cue choice; keep duplicate cues; Cloud Sync paths | SYNC-01 | partial: B1 is XML only | B1 (read) |
| Rekordbox 5 XML | Keeps tempo change points | SYNC-01 | covered | — |
| Serato 3/4/5 import | Crates, cue loops, tempo grids, parent-crate tracks as a list | SYNC-02 | partial | B1 |
| Engine DJ import | Source drive, library path override, recover lost playlists | SYNC-04 | partial | B2 |
| Traktor import, cue-type mapping | Load/fade/loop/grid markers → cues; original type kept for the trip back | SYNC-03/11 | partial | B1 |
| VirtualDJ import | My Lists, virtual folders, fluid grids, home override | SYNC-05 | covered | — |
| djay Pro import/sync | Win/mac (Linux via Wine), fluid grids, loops | SYNC-06 | P2 today | V1 |
| Apple Music import | Music app on mac, XML elsewhere, skips cloud-only | SYNC-07 | partial | V1 |
| Pioneer USB import | Full/Playlist/Modified; USB wins; report | SYNC-12 | covered | — |
| M3U/M3U8 + folder import | Drop folders/M3U → playlists mirroring the tree | — | missing | B1 |
| Smartlist import from apps | Smart playlists → smartlists on full import | — | missing | V1 |
| **Sync / conversion** |||||
| Sync modes Full / Playlist / Modified | Mirror / add-only / changed | sync.md | covered | — |
| Rekordbox XML + direct DB | Direct write recommended; app must be closed | SYNC-01, SAFE-05 | partial | V1 |
| Rekordbox cue destination presets | Default/hot/memory/all→hot/all→memory/both | SYNC-11 | partial | B1 |
| Beatgrid lock on sync | Default / lock all / unlock all | — | missing | B1 |
| Excluded from sync | Name prefix or a custom tag skips lists/tracks | — | missing | B1 |
| Color conversion + palette restriction | Snap; optionally limit to target palette | SYNC-08 | partial | B1 |
| Key conversion options | Original/Camelot/Open Key (leading zero)/musical/custom text per key | SYNC-08 | partial | B1 |
| Field mappings | Any→any; overwrite/append; multi-source; Extra 1/2; number+name | SYNC-08 | partial | B1 |
| Custom-tag export format | Hashtag/comma/semicolon; one category only | SYNC-08/TAG-04 | partial | B1 |
| Field compatibility matrix | Which fields each app supports | sync.md | partial: not user-facing | B1 |
| Serato sync | Serato 3/4/5 stores, rollback, 128-marker cap, smart crates | SYNC-02, SAFE-02 | covered | — |
| Traktor NML sync | Direct write, daily NML backup, cue kinds back | SYNC-03 | covered | — |
| Engine sync to hardware | Desktop/USB/Dropbox; copy music; 2 % free space; art; eject | SYNC-04/12 | partial | B2 |
| VirtualDJ sync | Smartlists → filter folders; "ignore" folder | SYNC-05/14 | partial | B2 |
| Apple Music export | iTunes XML for the Music app | SYNC-07 | missing | V1 |
| Pioneer USB write (OneLibrary + DeviceLibrary) | Player DB without Rekordbox; copy files; waveforms; reserve; safe stop | SYNC-12 | partial: read only | V1 |
| CDJ compatibility modes | Warn/auto-fix (re-encode on the USB copy only) | — | missing | V1 |
| USB cleanup + lost-and-found file | Orphan cleanup; contact file | — | missing | V1 |
| DeckConnect | Pro DJ Link load + live cue sync | — | missing | P2 |
| Smartlist compatibility badges | Per-app check, else static list | SYNC-14 | partial | V1 |
| Beatshift correction | MP3 decoder-offset grid fix on import/sync | SYNC-11 | covered (verify) | — |
| Beatshift Fixer (re-encode) | Re-encode MP3 to align offsets | FILE-03 | missing | P2 |
| Target DB backup, app-running check | Week retention; refuse while open | SYNC-10, SAFE-05 | covered | — |
| **Library / browser** |||||
| Inline editing | Double-click, Tab, Ctrl+↑/↓ same field next track | LIB-02, TAG-01 | covered (F2) | — |
| Column chooser; dash for empty | Real 0 vs empty | LIB-02 | covered | — |
| Status columns | Analysis state, file state | LIB-02 | partial | B1 |
| Missing-folder detection | On-view checks; whole folder flagged | LIB-08 | partial | B1 |
| Waveform preview column | Click plays a short preview | — | missing | B2 |
| Compatible-key highlight | Pill on keys that mix with the loaded track | — | missing | B1 |
| Per-column search + operators | Accent-insensitive; None; ranges; negation; key notations; dates | LIB-03/13 | covered; "empty" partial | B1 |
| Active-filters bar | Remove one/all; save as smartlist | LIB-03 | partial | B1 |
| Match highlighting | Highlight matched text | — | missing | B1 |
| Multi-sort | Third click clears; tags by count | LIB-02 | covered | — |
| Per-list view memory | Scroll/sort/filters/selection per list | LIB-03 | partial | B1 |
| Status bar | List name, selected/total, total duration | — | partial | B1 |
| Reload tags from file | Re-read chosen fields; undo per field | — | missing | B1 |
| Drag tracks out | To other apps / desktop | — | missing | V1 |
| Sidepanel | Second browser beside the main one | — | missing | V1 |
| Action Center | Palette also finds tracks/playlists/store | SYS-05 | partial | B1 |
| Find popup | Scoped search with actions on results | LIB-13 | partial | B1 |
| Archive | Hide without deleting; date archived; cleanup helper | — | missing | B1 |
| Watch folder / Incoming | Auto-import; done actions; hide option; delete | LIB-07 | covered (B2) | B2 |
| Extra fields | Mix, Producer, Lyricist, Publisher, Comment 2, Extra 1/2, Danceability, Popularity, Happiness, Date Archived | — | missing | B1 |
| Multiple libraries | Up to 5, switch + restart | — | missing | V1 |
| Local path mappings | One DB, two computers | LIB-14 | partial | V1 |
| Statistics | Library stats | LIB-11 | covered | — |
| Track Timeline | Energy/BPM/key lanes, also for history | LIB-10 | covered | — |
| Undo history | Fixes, cleanups, recipes, lookups, cue gen, deletes | LIB-12 | covered (ours persists) | — |
| Backups | Manual, pre-import, daily, 1-month retention, restore | SYS-01 | covered | — |
| Cloud DB backup / music storage | Hosted | SYS-02 | partial (BYO); hosting skip | P2 |
| **Tags & editing** |||||
| Track editor | Multi-track mixed values; art replace/remove/reload | TAG-01, LIB-09 | covered | — |
| Recipes: casing | Upper/lower/title/sentence on any field | FIX-02/TAG-01 | partial | B1 |
| Recipes: field ops | Copy/move/merge/prefix/suffix/swap/split | TAG-01 | partial | B1 |
| Recipes: text ops | Remove/replace/extract/shorten; strip emoji; brackets; extension | TAG-02 | partial | B1 |
| Recipes: number ops | Increase/decrease | — | missing | B1 |
| Recipes: tag ops | Hashtag import; add/remove/replace/clear | TAG-03 | partial | B1 |
| Recipes: cue ops | Delete, recolor, rename, quantize, shift, sort, toggle loops | — | missing | B2 |
| Recipes: grid ops | Delete, round, quantize, half/double, fit range | FIX-02 | partial | B2 |
| Recipes: other | Mark incoming; remove from all playlists; date added from file | — | missing | B1 |
| Custom tags | Reorder; type-to-filter popup; numbered hotkeys | TAG-03 | partial | B1 |
| Tags page "show tracks" | OR within, AND across categories | TAG-03/LIB-13 | partial | B1 |
| Import Rekordbox MyTags | Into an "Imported" category | SYNC-01 | partial | V1 |
| Find Tags & Album Art | + energy, danceability, popularity, happiness; instant/interactive | TAG-05/06 | partial | V1 |
| Find Tags options | Original release; genre main/sub; genres → tags | TAG-05/09 | partial | V1 |
| Interactive tag review | Batches, diffs, accept/reject keys | TAG-05 | covered | — |
| Auto lookup for new tracks | On arrival | TAG-09 | partial | P2 |
| Write tags to file | Per-field choice | TAG-07 | partial | B2 |
| Auto-write tags | On change | — | missing | B2 |
| Import tags from CSV | Match by location or artist+title | — | missing | V1 |
| Mixed In Key import | Read MIK key/energy from tags | — | missing | B2 |
| **Quick Fixes / cleanup** |||||
| Remove number prefix | — | FIX-02 | covered | — |
| Fix casing | — | FIX-02 | covered | — |
| Remove URLs | or clear the field | FIX-02 | partial | B1 |
| Fix encoded characters | HTML entities | FIX-02 | partial | B1 |
| Extract remixer | — | FIX-02 | covered | — |
| Extract mix from title | To a Mix field, normalized | — | missing | B1 |
| Add remix parentheses | — | FIX-02 | partial | B1 |
| Remove garbage characters | Spaces + edge symbols | FIX-02 | partial | B1 |
| Replace characters with space | e.g. `_` | — | missing | B1 |
| Extract artist from title | Choose the artist part | FIX-02 | covered | — |
| Remove common text | Key/energy/BPM prefixes; "Original Mix" | FIX-02 | partial | B1 |
| Remove promotional text | Promo phrases, catalog numbers, pool tags | FIX-02 | partial | B1 |
| Smart Fix ignore list | Per-track ignore + reset | — | missing | B1 |
| Genre cleanup | Counts; rename/merge/delete; main genres; lock; → tags | FIX-02 | partial: no UI | B1 |
| Artist cleanup | Merge variants; lock; include remixer/producer… | — | missing | B1 |
| **Utilities** |||||
| Find broken tracks | Decode scan for corrupt/truncated; report | LIB-08 | partial | B1 |
| Find lost tracks | One or many | LIB-08 | covered | — |
| Relocate path replace + extension swap | WAV→MP3 | LIB-14 | partial | B1 |
| Find unused files | Audio not in library; delete + report | — | missing | V1 |
| Duplicates: methods | Audio signature, tags | DD-01 | covered | — |
| Duplicates: tolerance + ignore parentheses | None/Low/Med/High | DD-02 | partial | B1 |
| Duplicates: scope | Library / playlists | DD-01 | covered | — |
| Duplicates: duration limits | 15 s – 25 min | DD-01 | covered | — |
| Duplicates: resumable scan | Cached signatures | DD-01 | partial | B1 |
| Duplicates: keeper preferences | Incl. "title/field contains word", never keep missing | DD-03 | partial | B1 |
| Duplicates: lock, auto-lock, save unlocked to playlist | — | DD-05 | partial | B1 |
| Duplicates: take/copy tags and cues from | — | DD-04 | partial | B1 |
| Duplicates: manual merge | Any chosen tracks | — | missing | B1 |
| Duplicates: archive losers, re-point playlists, sum plays | Non-destructive | DD-04 | partial | B1 |
| Playlist occurrence | Exactly/at least/at most N lists | — | missing | B1 |
| **Playlists & smartlists** (see lexicon-screens.md) |||||
| Favorite playlists | Drop targets + hotkeys | — | missing | V1 |
| Save filters as smartlist | Report non-convertible filters | — | partial | B1 |
| Smartlist Generator | Per value/category/range; re-runnable | PL-03 | covered | — |
| Tool: merge / cross reference / rewrite order | — | PL-04 | covered | — |
| Tool: sort playlists | Children A–Z/Z–A/count | — | missing | V1 |
| Tool: prefix | Number/text prefixes | — | missing | V1 |
| Share | Clipboard (numbered); CSV/M3U/HTML/PDF with columns | PL-04 | partial | B1 |
| Share to streaming services | — | ONL-02 | partial | P2 |
| **Player / analysis** |||||
| Analyze popup | Choose analyses; length limits | ANA-09 | partial | B2 |
| Grid static/fluid/auto | — | ANA-02 | partial | B2 |
| Track BPM for multi-tempo | First marker or most common | — | missing | B2 |
| Waveform styles/colors | Redraw without re-analysis | ANA-01 | partial | B2 |
| Cue generator events | Intro, mix-in, drops, breakdowns, end | ANA-05 | covered | — |
| Cue templates: anchors ± beats | — | ANA-05 | partial | B2 |
| Custom-cue anchors; intro modes | — | — | missing | B2 |
| Emergency loop; active loops | — | — | missing | B2 |
| Cue templates for manual cueing | Hotkeys | — | missing | B2 |
| Cue/beatgrid editors, quantize | — | ANA-06/07 | covered | — |
| Metronome; beat jump; queue | — | — | missing | B2 |
| Overview markers | Minute/bar/beat, tempo changes | ANA-01 | partial | B2 |
| Player settings | Output device, load position, ms display, scratch, autoplay | LIB-05 | partial | B2 |
| Hotkeys | Multiple per action, hints, media + global keys | SYS-05 | partial | V1 |
| **Discovery / online / platform** |||||
| Mixable Tracks | Offline 0–100 next-track score; save as playlist | PL-07 | missing | V1 |
| Ghost Curator | Follows live decks, suggests next | PL-07 | missing | P2 |
| Track Matcher | Paste text/CSV → library matches | — | missing | V1 |
| Track Discovery | Online recommendations | — | missing | P2 |
| History extras | Copy as text; deleted sets stay deleted | HIST-01/02 | partial | V1 |
| Charts / Beatport / Store links / Streaming | — | ONL-01/02 | P2 | P2 |
| Move & rename files | Favorite folders; patterns | FILE-01/02 | covered | — |
| Auto move/rename on Incoming | — | FILE-02 + LIB-07 | partial | V1 |
| Local API | Token; per-client prompt; port; LAN | SYS-03 | partial (we stay localhost-only) | V1 |
| Stream Deck | Via Local API | — | missing | P2 |
| Plugins / Mobile app | — | SYS-04/07 | P2 | P2 |
| Linux via Wine paths | DJ-app path override | ADR-0001 | partial | V1 |
| Settings: automatic actions | Auto analyze/cues/re-encode/write tags/lookup | LIB-07/FIX-04 | partial | B2 |
| Settings: general | Start screen, formats, harmonic vs fuzzy, path overrides | SYS-05 | partial | B1 |
| Settings: reset hints/dismissed | — | — | missing | B1 |
| Plans and gating | Paid tiers | BIZ-01 | better: nothing gated | — |

Caveat: smart-fix, settings and sync pages were read from the condensed all-in-one page; small options may be missing.

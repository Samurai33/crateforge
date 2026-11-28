# ADR-0004: UI primitives — TanStack Virtual grid + React Aria Components

**Status**: accepted · revised 2026-11-28 after T000 spike (supersedes the "RAC Table for everything" version)

## Context
The track table (100k+ rows, 20+ columns) is the heart of the app and must meet WCAG 2.2 AA with the
WAI-ARIA APG **grid** pattern. Two candidates were benchmarked in T000 (`spike/`, PR Samurai33/crateforge#2).

## Spike results (100,000 rows × 20 columns, 24 px rows, 640 px viewport)
| Webview | Variant | Steady scroll fps | p95 frame | Fast fling fps | Key → paint p95 | Mount* |
|---|---|---|---|---|---|---|
| Chromium 158 (headless, no GPU) | **RAC Table + Virtualizer** | **9.8** | 100 ms | 7.0 | **4,033 ms** | 9.3 s |
| Chromium 158 (headless, no GPU) | **TanStack Virtual + own grid** | **58.0** | 16.8 ms | 48.6 | **33.6 ms** | 5.0 s* |
| Chromium 158 (headless, no GPU) | Canvas waveform 1200×140 | 60.0 | 16.7 ms | — | — | 33 ms |
| Chromium 158, 2,000 rows | RAC | 28.3 | 66.7 ms | 20.0 | 209.8 ms | 0.3 s |
| WebKitGTK 2.52 (Tauri, Xvfb) | all | _pending — fill from CI job summary_ | | | | |
| WKWebView (macOS 15, CI) | all | _pending_ | | | | |
| WebView2 (Windows 2022, CI) | all | _pending_ | | | | |

\* Mount includes tearing down the previous variant; key latency of 33 ms = 2 frames, the measurement floor.

**Reading**: RAC's collection model rebuilds/diffs per row and degrades with item count (already failing at
2k rows; unusable at 100k). TanStack Virtual is O(visible rows) and hits the 60 fps budget. Canvas waveform is
not a bottleneck.

## Decision
1. **All large/virtualized collections** (track table, dupes results, sync/fix diff tables, history, big playlists)
   use **TanStack Virtual + TanStack Table (headless) + our own APG grid implementation** in
   `src/components/grid/` (roles `grid/row/gridcell/columnheader`, `aria-rowcount`/`aria-rowindex`,
   `aria-activedescendant` focus model, keyboard per UX.md §2, live-region announcements, multi-select).
   This component is a **first-class product module** with its own a11y review (VoiceOver + NVDA) at the gate.
2. **React Aria Components** stay for every other interactive primitive: Menu, Dialog, Popover, ComboBox,
   Tabs, Slider, Toast, Tree (sidebar playlists — small, < 5k nodes), DnD hooks, focus utilities, i18n formatters.
3. UI never holds the whole library: the grid asks the backend for windows (ARCHITECTURE §3) keyed by row index,
   with an LRU of ~2k rows. The spike's in-memory 100k array is the *upper bound*, not the design.

## Consequences
- We own the grid's a11y — budgeted as its own epic (Beta 1) with VoiceOver/NVDA verification.
- Re-run `spike/` on real hardware (M1 Mac, mid Windows laptop) before Beta 1; update the table above.

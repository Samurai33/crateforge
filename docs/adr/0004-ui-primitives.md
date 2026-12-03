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
| WebKitGTK 2.52 (Tauri, Xvfb, software GL) | RAC | **7.8** | 213 ms | 5.1 | **1,845 ms** | 12.8 s |
| WebKitGTK 2.52 (Tauri, Xvfb, software GL) | TanStack | **56.0** | 26 ms | 29.8 | **33 ms** | 56 ms |
| WebKitGTK 2.52 (Tauri, Xvfb, software GL) | Canvas waveform | 61.9 | 17 ms | — | — | 21 ms |
| **WKWebView (macOS 15 CI VM, no GPU)** | RAC | **0.07** | 15,014 ms | 4.1 | **22,729 ms** | 43.0 s |
| **WKWebView (macOS 15 CI VM, no GPU)** | TanStack | **53.8** | 29 ms | 39.6 | **36 ms** | 48 ms |
| WKWebView (macOS 15 CI VM, no GPU) | Canvas waveform | 60.0 | 18 ms | — | — | 309 ms |
| WebKitGTK 2.52 (Ubuntu 24.04 CI) | RAC | 9.9 | 177 ms | 5.6 | 1,547 ms | 11.0 s |
| WebKitGTK 2.52 (Ubuntu 24.04 CI) | TanStack | 61.7 | 17 ms | 41.7 | 33 ms | 55 ms |
| WebKitGTK 2.52 (Ubuntu 24.04 CI) | Canvas waveform | 62.2 | 17 ms | — | — | 18 ms |
| WebView2 / Edge 131 (Windows 2022 CI) | RAC | 14.8 | 78 ms | 8.4 | 6,039 ms | 9.8 s |
| WebView2 / Edge 131 (Windows 2022 CI) | TanStack | 64.0 | 15.7 ms | 59.0 | 32.6 ms | 76 ms |
| WebView2 / Edge 131 (Windows 2022 CI) | Canvas waveform | 64.0 | 15.7 ms | — | — | 27 ms |

\* Mount includes tearing down the previous variant; key latency of 33 ms = 2 frames, the measurement floor.

**Reading**: on every engine measured, RAC's collection model rebuilds/diffs per row and degrades with item count (already failing at
2k rows; unusable at 100k). TanStack Virtual is O(visible rows) and hits the 60 fps budget. Canvas waveform is
not a bottleneck.
**WKWebView is the binding constraint**: RAC is unusable there (0.07 fps, 43 s mount, 22.7 s key latency), and the
TanStack grid is the only engine below the bar (53.8 fps, p95 29 ms, fling 40 fps on a GPU-less CI VM). WebView2 passes
comfortably; WebKitGTK passes on CI and is marginal on software GL. → The grid epic (E04) must win headroom on WebKit
(requirements below), and **macOS is the performance reference platform** for every UI PR.

**Spike lessons (bugs found, now rules)**
- Plain `cargo build` leaves Tauri's `custom-protocol` feature off → the binary loads `devUrl` and shows a blank page.
  Every Tauri crate declares `default = ["custom-protocol"]` (or builds only via `tauri build`).
- Virtualized rows need inline `style` → CSP `style-src-attr 'unsafe-inline'` (SECURITY.md §2).
- `macos-14` runners are retired; GNU `timeout` doesn't exist on macOS runners.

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

## Grid performance requirements (E04 scope)
- Fixed row height; rows are `React.memo` keyed by row id; scrolling must not re-render the grid root (read scroll offset in the virtualizer only).
- `contain: strict` on the scroller, `contain: content` + `will-change: transform` on rows; no per-cell borders/shadows (one row border).
- Column virtualization when > 12 columns visible (cells = visible rows × visible columns, target < 600 DOM nodes).
- Overscan 6–8 rows; fast-fling mode renders lightweight placeholder rows until scrolling settles (100 ms idle).
- Bar to close E04: ≥ 58 fps steady, p95 ≤ 20 ms, fling ≥ 45 fps on **macOS CI (WKWebView)** and WebKitGTK CI; spike numbers above are the baseline to beat (mac today: 53.8 / 29 ms / 40).
- The spike harness (`spike/`) becomes the grid's perf benchmark in CI (E04), run on every PR touching `src/components/grid/`.

> NOTE (2026-12-02, E04 part 2): the T000 spike became `bench/grid/` (real `Grid`, 100k-row windowed source) and
> runs in CI (`grid-perf.yml`) on macOS WKWebView + WebKitGTK. Measured there: per-row `will-change`/`contain` gave no
> scroll gain and cost keyboard paging on macOS (51.8 vs 60 fps), so rows carry neither; the scroller keeps
> `contain: strict`. Fling placeholders start at 30 px/ms (≥ ~20 rows/frame) — at 3 px/ms a normal trackpad swipe
> showed skeleton rows and steady scroll fell to 33 fps. First green run: mac 60 fps / p95 18 ms / fling 60;
> WebKitGTK 63 / 17 / 62. Bar unchanged.
> NOTE (2026-12-02, later): an interleaved A/B (median of 3 each) showed the row hints make no difference (mac 29.5 vs
> 30.7 fps, WebKitGTK 63.2 vs 63.0), while the macOS CI VM swung 25–60 fps across runs for the same grid. Decision:
> (owner-approved) the bar is **enforced on WebKitGTK** (stable run to run) and **reported only on the macOS CI VM**; the real-hardware
> Mac run listed under Consequences sets the macOS gate before Beta 1 (E12). Bench metrics are medians of 3 runs.
> NOTE (2026-12-02, real hardware): `bench/grid` on an Apple M2 MacBook (8 GB, macOS 26.7, WKWebView, 1280×762 @2x),
> 3 runs: steady **60 fps / p95 18 ms**, fling **60 fps** (p95 18 ms), keyboard PageDown 56.4–57.7 fps (p95 30–31 ms),
> DOM nodes max 818–823. Identical on all 3 runs: the bar passes on a real Mac, and the CI VM's 25–60 fps swing is the VM,
> not the grid. The macOS gate for E12 = this bar on real hardware; CI macOS stays report-only.

## Consequences
- We own the grid's a11y — budgeted as its own epic (Beta 1) with VoiceOver/NVDA verification.
- Re-run `spike/` on real hardware (M1 Mac, mid Windows laptop) before Beta 1; update the table above.
  (Mac done 2026-12-02 with `bench/grid`, which replaced `spike/`: see the real-hardware note above. Windows still open.)

# T000 — webview performance spike (throwaway)

Measures, on each real webview, with 100,000 synthetic tracks × 20 columns:

| Variant | What |
|---|---|
| `rac` | React Aria Components `Table` + `Virtualizer` (`TableLayout`, 24 px rows) |
| `tanstack` | TanStack Virtual + hand-written APG grid roles/keyboard |
| `waveform` | Canvas 2D scrolling 3-band detailed waveform, 1200×140 |

Metrics: steady scroll (12 rows/frame, 4 s), fast fling (400 rows/frame, 2 s), ArrowDown key → painted frame latency (60 samples), mount time.
Pass bar (ADR-0001): ≥ 58 fps avg steady scroll, p95 frame ≤ 20 ms, key latency p95 ≤ 50 ms.

## Run
```bash
pnpm install
pnpm exec vite build
```
Browser (Chromium proxy for WebView2):
```bash
ROWS=100000 node bench/run-chromium.mjs
```
Real webview via Tauri (prints `BENCH_REPORT {json}` and exits):
```bash
cd src-tauri && cargo build --release && CF_BENCH_EXIT=1 ./target/release/cf-spike
```
Interactive: `pnpm tauri dev` (results shown on the page).

CI: `.github/workflows/spike-webview-perf.yml` runs it on macOS (WKWebView), Windows (WebView2), Ubuntu (WebKitGTK) and puts each JSON in the job summary.

> CI runners and this container have no GPU → absolute numbers are pessimistic; compare variants **relative** to each other on the same webview. Confirm on a real Mac with `pnpm tauri dev`.

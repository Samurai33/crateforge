# Grid benchmark (ADR-0004)

Measures the **real** grid (`src/components/grid/Grid.tsx`, imported by relative path, never copied)
over a 100,000-row in-memory source shaped like the app's windowed source (`useTrackWindow`:
200-row pages, 12-page LRU, a few ms of fake IPC latency), with 12 columns using the app's own
formatters and cell shapes. It runs inside a tiny Tauri shell so the numbers come from the real
platform webview (WKWebView, WebKitGTK, WebView2).

| Scenario | What |
|---|---|
| steady | `scrollTop` advanced at a constant 7200 px/s (~5 rows/frame at 60 Hz) for 5 s (after a 1.5 s warm-up) |
| fling | 400 rows per frame jumps, bouncing between the ends, 3 s (placeholders while pages load) |
| keyboard | `PageDown` key events every other frame (~30 Hz) for 3 s, selection and focus following |

Report (one line on stdout, `BENCH_REPORT {json}`): `fps`, `p95_ms` (steady), `fling_fps`,
`dom_nodes_max`, plus `fling_p95_ms`, `keyboard_fps`, `keyboard_p95_ms` and per-scenario details.

Bar (ADR-0004): steady `fps >= 58`, steady `p95_ms <= 20`, `fling_fps >= 45`. The thresholds live as
env vars at the top of `.github/workflows/grid-perf.yml` (`MIN_FPS`, `MAX_P95_MS`, `MIN_FLING_FPS`);
`check.mjs` reads the same names.

## Run locally

```bash
pnpm install
pnpm --filter grid-bench build                # tsc + vite -> bench/grid/dist
pnpm --filter grid-bench run:native           # cargo run --release (the shell) + check.mjs
```

Or step by step: `cargo build --release --locked --manifest-path bench/grid/src-tauri/Cargo.toml`,
then run `bench/grid/src-tauri/target/release/cf-grid-bench > bench/grid/out.log` and
`node bench/grid/check.mjs bench/grid/out.log`. Rebuild `dist` after changing the grid: the shell
embeds it at compile time. The shell stops itself after `CF_BENCH_TIMEOUT_SECS` (default 180).

In a browser: `pnpm --filter grid-bench dev`, open `http://localhost:1421/?steady=3000&rows=100000`
(`rows`, `steady`, `fling`, `keys`, `warmup` override the defaults); the report is shown under the grid and
stored in `window.__BENCH__`.

The bench is its own pnpm package (`bench/grid`) and its Tauri crate is its own Cargo workspace
(excluded from the root one), so `pnpm check` and the app build don't touch it.

## CI

`.github/workflows/grid-perf.yml` runs on every PR touching `src/components/grid/**`, `bench/grid/**`
or the workflow, on macos-15 (WKWebView) and ubuntu-24.04 (WebKitGTK under `xvfb-run`), writes the
numbers to the job summary and fails the job when the bar isn't met.

> NOTE (E04): CI runners have no GPU and no real display (software rendering), so absolute numbers are
> pessimistic and WebKitGTK under Xvfb has no vsync (rAF is timer-driven), which can cap fps just
> under 60. If the 58 fps bar proves flaky purely from runner noise, the fix is an ADR-0004 edit by the Tech
> Lead (e.g. a median of 3 runs), not a silent change here. Windows (WebView2) is not in CI; local runs
> there are Chromium-based and indicative only. A real-Mac check (`pnpm tauri dev`) stays part of the
> release gate. ADR-0004 should say this benchmark (`bench/grid`) replaced the T000 spike harness.

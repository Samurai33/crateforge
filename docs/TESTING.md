# Testing policy

**During feature work: no test writing.** Gate = `cargo check`, `cargo clippy -D warnings`, `pnpm typecheck`, `pnpm lint`.
Tests are written and run in a **release gate** task (ROADMAP T056, T081, …) before shipping to users.

## Release gate checklist (run in this order)
1. **Unit (Rust)** — write table tests for pure algorithms now, in one sitting:
   - `cf-dedupe`: dupeGuru doc examples must hold — `a b c d`/`c d e` = 57; weighting `ab cde fghi`/`ab cde fghij` = 53; Dolly/Whitney fields = 0; White Stripes no-order = 100; similar words `Stripes/Stripe` = 100.
   - `cf-core::key` round-trips for all 24 keys × all notations.
   - `cf-db::query` parser cases; smartlist SQL compile cases.
   - Smart fixes: one example row per fix from smart-fixes.md.
2. **Format round-trip (most important — data loss risk)**: for each adapter, `fixtures/<app>/` real libraries →
   import → export → re-import ⇒ identical Snapshot (tracks, cues incl. slot/color/label, grids, playlists order). Serato GEOB byte-equal after tag write.
3. **Safety**: simulate verify mismatch → rollback restores backup byte-identical. Mirror mode requires confirm.
4. **Perf (PERF-01)**: synthetic 100k-track library (`cargo run -p cf-bench -- gen 100000`) → check every budget in PRD §5. Fail gate if any regresses >10 %.
5. **E2E smoke (Playwright on `tauri dev` webview via WebDriver / or UI in browser with mocked bindings)**: import folder → search → edit tag → undo → create smartlist → find dupes → merge → export Rekordbox XML.
6. **Security**: `cargo fuzz` each parser target 10 min, zero crashes (SECURITY.md §3); `cargo deny check`; `pnpm audit --prod`; verify CSP/capabilities unchanged vs reviewed baseline (`src-tauri/capabilities/*.json` diff).
7. **Accessibility**: axe-core over every screen (0 serious/critical), keyboard-only walkthrough of the E2E flow, VoiceOver (mac) + NVDA (win) pass on table, sidebar tree, dialogs; contrast script on all themes.
8. **Compatibility**: UI smoke on WKWebView (mac), WebView2 (win), WebKitGTK (linux); installers on clean VMs (macOS 11, Windows 10 1809, Ubuntu 22.04).
> NOTE (E12): automated in `.github/workflows/e2e.yml` (every PR): `e2e/a11y.spec.ts` runs axe on ~45 screens/dialogs in
> dark, light and both high-contrast themes plus a 200 % zoom / reduced-motion pass (no horizontal page overflow);
> `e2e/keyboard.spec.ts` walks the step-5 flow with keys only; `pnpm check:contrast` checks the token pairs; all specs run
> in Chromium and Playwright WebKit (the WebKit engine, not WKWebView itself). VoiceOver/NVDA, the real webviews and the
> macOS 11 / Windows 10 VMs stay manual; the Linux clean-install check runs in `release.yml`.
9. **Manual**: open exported library in each real DJ app (mac + win), check 10 tracks with cues visually.

## CI
- PR: check + clippy + typecheck + lint only (fast).
- Release tag: full gate 1–5 on macOS + Windows runners, then `tauri build` + sign + notarize.
> NOTE (E12): `.github/workflows/release.yml` — a `v*` tag runs `cargo test --workspace`, cf-bench 100k and the E2E smoke on
> macOS + Windows, builds the installers (macOS universal, Windows NSIS/MSI, Linux deb/rpm/AppImage built on Ubuntu 22.04),
> signs them when the Apple / Windows secrets exist, installs the .deb on a clean `ubuntu:22.04` container and checks the
> app starts (step 8, automated part), then drafts a GitHub prerelease with SHA256SUMS. A PR editing the workflow is a dry run.

# ADR-0001: Tauri 2 + Rust core + React UI

**Status**: accepted (re-evaluated 2026-11-28 for security / compatibility / zero-warning builds)

## Context
Needs: 100k-track performance, heavy DSP, binary format parsing of untrusted files, native file ops,
mac + win (+ linux for Mixxx users), **secure by design**, clean builds, Claude-friendly codebase.

## Options
| Option | Security | Compatibility | Perf | Verdict |
|---|---|---|---|---|
| **Tauri 2 + Rust** | Default-deny capability ACL per window, scoped permissions, strict CSP with build-time nonces/hashes, isolation pattern, mandatory signed updates; Rust memory safety for parsers | Uses OS webview: WKWebView (mac), WebView2/Chromium (win), WebKitGTK (linux) → rendering/perf can differ | Native core, tiny bundle | ✅ **chosen** |
| Electron | Strong if hardened (contextIsolation, sandbox, no nodeIntegration), but large surface; Node in main process; must ship Chromium updates fast | Identical Chromium everywhere | Heavy RAM; DSP needs native addons anyway | Fallback |
| Qt / C++ | Memory-unsafe parsers (main attack surface here) | Native | Best | ❌ |
| Flutter + Rust | OK | Consistent | Weak data-grid/a11y ecosystem for desktop | ❌ |

## Decision
Tauri 2. The attack surface that matters most for us is **parsing untrusted audio files and DJ databases** —
Rust wins that decisively. Tauri's ACL gives least-privilege IPC that Electron needs hand-rolled.

## Known risk & mitigation (the one real weakness)
WebKit (mac/linux) vs Chromium (win) differences, especially big virtualized tables and canvas.
1. **T000 spike before any feature** (done — see ADR-0004 results; Tauri kept, RAC Table replaced): 100k-row virtualized table + scrolling waveform canvas, measured on
   WKWebView, WebView2, WebKitGTK. Pass = 60 fps scroll, < 16 ms input latency on a 2020 MacBook Air M1 / mid Windows laptop.
2. Use only Baseline-widely-available web features (check MDN Baseline); no Chromium-only APIs.
3. Audio playback in Rust (cpal), not `<audio>` → identical codec support everywhere.
4. CI runs UI smoke on all three webviews at release gate.
5. **Reversibility**: crates never depend on Tauri. If T000 fails, swap the shell to Electron + `napi-rs`
   bindings over the same crates and the same React UI (cost: shell + IPC layer only).

## Consequences
- Safari Web Inspector for mac debugging.
- WebView2 Evergreen bootstrapper embedded in the Windows installer (offline installer option).
- Minimum OS: macOS 11+, Windows 10 1809+, Linux with WebKitGTK 4.1 (Ubuntu 22.04+).

# ADR-0001: Tauri 2 + Rust core + React UI

**Status**: accepted · 2026-11-28

## Context
Need 100k-track performance, heavy DSP, binary format parsing, native file ops, mac+win, small team coding with Claude.

## Options
| Option | + | − |
|---|---|---|
| Electron + Node | huge ecosystem; Lexicon itself is web-tech | slow DSP (needs native addons), RAM heavy |
| **Tauri 2 + Rust** | native speed, rayon, safe binary parsing, small bundles, Linux free | Rust compile times; webview differences (WebKit on mac) |
| Qt/C++ | native UI | slow to build UI, Claude less productive, licensing |
| Flutter + Rust (frb) | nice UI | weaker table/virtualization ecosystem for 40-column data grids |

## Decision
Tauri 2 + Rust workspace + React 19/TS. All logic in crates (testable, reusable for Local API/CLI). UI is a thin client over typed IPC.

## Consequences
- Audio playback in Rust (cpal), not `<audio>` — consistent formats across webviews.
- Use `sccache` + `cargo check` loop to keep iteration fast; split crates to limit rebuild scope.

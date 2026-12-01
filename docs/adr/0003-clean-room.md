# ADR-0003: Clean-room implementation & licensing

**Status**: accepted · 2026-11-28

- dupeGuru is GPL-3: we reimplement its *documented algorithms* (help docs) — never copy its code.
- Lexicon is proprietary: we match features/behaviors, never its UI assets, name, or code. Own brand and design.
- Format parsers: may read MIT/MPL references (pyrekordbox, rekordcrate, triseratops) and use MPL/MIT crates as dependencies; GPL/LGPL code (Mixxx, libdjinterop, aubio, Chromaprint C) is reference-only unless dynamically linked and license-reviewed.
- ML models: no CC BY-NC (e.g. Essentia models) in a commercial build.
- Run `cargo deny check licenses` in the release gate; allow-list: MIT, Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-*, ISC,
  Zlib, MPL-2.0, Unicode-*, CC0-1.0, BSL-1.0, CDLA-Permissive-2.0 (amended 2026-12-01: the last four plus the LLVM exception are
  permissive and common in the Rust/Tauri tree — CDLA-Permissive covers Mozilla's CA root data). `deny.toml` mirrors this list exactly.

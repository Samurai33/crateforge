# CrateForge — CLAUDE.md

**A Lexicon DJ-class library manager.** Lexicon feature parity is THE goal; everything is judged
against "does Lexicon do this, and do we do it as well or faster?". The duplicate finder is one
Lexicon feature (Utility → Find Duplicates) whose engine borrows dupeGuru's proven algorithms.
Local-first, offline, fast on 100k+ tracks. Codename "CrateForge" (renameable).

## Read before coding
- Product scope & feature IDs: @docs/PRD.md
- Architecture, crates, DB schema, IPC: @docs/ARCHITECTURE.md
- Milestones → epics (what ships when, exit criteria): @docs/tasks/ROADMAP.md · release plan: docs/adr/0005-release-plan.md
- Roles, cadence, Definition of Done: @docs/TEAM.md
- Community pain points & safety principles (why SAFE-* exist): `docs/COMMUNITY.md`
- Feature specs (open only the one you are implementing): `docs/features/*.md`
  (library.md also covers tags, files, history, backups, Local API)
- DJ software file formats: `docs/formats/dj-formats.md`
- Decisions already made (don't re-litigate): `docs/adr/`
- **Non-negotiable**: security rules @docs/SECURITY.md · zero-warning config @docs/QUALITY.md · UI/a11y rules @docs/UX.md

## Stack (fixed — see ADR-0001)
- Shell: **Tauri 2** · Core: **Rust 2024 edition**, Cargo workspace in `crates/`
- UI: **React 19 + TypeScript (strict) + Vite**; big lists = **TanStack Virtual + TanStack Table + our APG grid** (`src/components/grid/`), all other widgets = **React Aria Components** (ADR-0004); Tailwind v4 + own tokens, Zustand, TanStack Query, i18next (en + pt-BR), Lucide icons, Biome 2
- DB: **SQLite** (rusqlite, bundled, WAL, FTS5) · IPC types: **tauri-specta** (generated TS bindings, never hand-write)
- Audio: lofty (tags), symphonia (decode), rubato (resample), realfft (DSP), rusty-chromaprint (fingerprint)
- Hash: xxh3-128 (`xxhash-rust`) · Parallelism: rayon (CPU), tokio (IO/jobs)

## Commands
```bash
pnpm install                 # once
pnpm tauri dev               # run app (hot reload UI, rebuilds Rust)
cargo check --workspace      # fast compile check — run after every Rust change
pnpm check                   # = cargo fmt --check + clippy --all-targets -D warnings + cargo deny + tsc + biome ci (MUST be clean)
pnpm gen:bindings            # regenerate src/bindings.ts after changing a #[tauri::command]/#[specta] type
cargo test --workspace       # ONLY at release gate (see docs/TESTING.md)
```

## Layout
```
crates/
  cf-core/      domain types (Track, Cue, Playlist...), errors, no IO
  cf-db/        SQLite schema, migrations (PRAGMA user_version), repositories, undo history
  cf-scan/      filesystem walk, watch folders, file hashing, hash cache
  cf-tags/      read/write tags via lofty, normalization, smart fixes
  cf-audio/     decode, waveform, BPM/beatgrid, key, energy, cue generator, fingerprint
  cf-dedupe/    dupeGuru-equivalent engine (worded/fields/tags/contents/audio/folders)
  cf-formats/   import/export: rekordbox, serato, traktor, engine, virtualdj, m3u
  cf-jobs/      job queue, progress events, cancellation
  cf-online/    tag lookup providers (MusicBrainz, Discogs, Beatport...), rate limiting
src-tauri/      Tauri app: commands (thin), events, state wiring
src/            React UI: features/<feature>/..., components/{grid,ui} (grid = APG table, ui = RAC wrappers), lib/
docs/           specs (source of truth)
```

## Working mode (speed first)
- **Do not write tests during feature work.** Testing happens at release gate (docs/TESTING.md). Exceptions: pure algorithm functions in `cf-dedupe`/`cf-audio`, and **security guards** (`fs_guard`, protocol/input validators, parser limits), may get a tiny `#[cfg(test)]` table test when it's faster than reasoning.
- Verify with `pnpm check`. **Zero warnings** — fix them, never `#[allow]`/`biome-ignore` without a one-line reason comment.
- Don't run the full app unless the task is UI.
- Work inside the current milestone only. One epic = one branch `feat/<slug>` = one PR; tasks are commits. Tick ROADMAP boxes.
- Before a PR: run subagents `security-reviewer` and `ux-a11y-reviewer` on the diff; fix blocking findings.
- Scope changes = ADR edit by the Tech Lead (main session), never silently in code.
- If a spec is ambiguous, pick the simplest reasonable behavior, implement, and add a `> NOTE:` line in the spec. Don't stop to ask.
- Never copy code from dupeGuru (GPL-3) or Lexicon (proprietary). Implement from our specs.

## Rust rules
- `#![forbid(unsafe_code)]` in every crate. All file paths go through `cf-scan::fs_guard`. SQL only with bound params.
- Treat every audio file, tag, DJ DB and XML as hostile input: size limits, no panics, time budget (SECURITY.md §3).
- New Tauri command ⇒ add its permission to the window's capability file; never widen with wildcards or generic plugins.
- Errors: `thiserror` in libs, `anyhow` only in `src-tauri`. No `unwrap()` outside tests/`main`.
- Tauri commands are thin: validate → call crate fn → map error. Business logic lives in crates.
- Long work (>100 ms) = a job in `cf-jobs` (emits the typed `job-updated` event); never block a command.
- Write jobs: `JobMode::Write` (backup first, global lock) and one `cf_db::history::Batch` per user action.
- DB access through repository fns in `cf-db`; batch writes in a single transaction (`INSERT ... ON CONFLICT`). Prepared statements cached.
- CPU-heavy loops use `rayon::par_iter`; IO uses `tokio` with bounded concurrency (`num_cpus * 2`).
- Paths: store as UTF-8 `String` normalized (NFC, forward slashes internally); keep original for OS calls.
- Never mutate a user's audio file without: (1) job in "write" mode, (2) entry in `file_ops_log` for undo.

## UI rules
- Feature folders: `src/features/<name>/{components,hooks,api.ts,store.ts}`.
- All lists virtualized. Track table must scroll 100k rows at 60 fps on WKWebView (mac) — not just Chromium.
- Server state = TanStack Query over generated bindings; UI state = Zustand. No Redux, no Context for data.
- Keyboard-first: every action in the command palette, shortcuts in `src/lib/shortcuts.ts`.
- Virtualized collections use the shared grid only (RAC Table failed the 100k-row spike: 10 fps). Other widgets = React Aria Components (Tree, Menu, Dialog, ComboBox…); no hand-rolled ARIA when RAC has it.
- No string literals in JSX — i18n keys (`en`, `pt-BR`). Colors only via tokens; color never the only signal.
- Never `dangerouslySetInnerHTML`. Only Baseline-widely-available web APIs (WebKit + Chromium).

## Conventions
- Conventional commits (`feat(dedupe): ...`). Feature IDs from PRD in commit body (`Refs: DD-03`).
- Naming: Rust snake_case, TS camelCase, DB snake_case, IPC commands `domain_action` (e.g. `library_list_tracks`).
- Time: store UTC epoch ms (`i64`). Durations ms. BPM `f32` 2 decimals. Key stored as Camelot + Open Key + musical.

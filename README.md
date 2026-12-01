# CrateForge

Local-first DJ library manager aiming at full **Lexicon DJ** feature parity, plus fixes for what the
community complains about most: sync that never deletes, verified exports, cue integrity, a
dupeGuru-grade duplicate finder, and speed on 100k+ tracks.

| Doc | What it holds |
|---|---|
| [CLAUDE.md](CLAUDE.md) | How Claude works on this repo (stack, commands, rules) |
| [docs/PRD.md](docs/PRD.md) | Every feature with an ID and its release (B1/B2/V1/P2) |
| [docs/COMMUNITY.md](docs/COMMUNITY.md) | Community pain points mapped to features |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crates, DB schema, IPC, jobs, performance patterns |
| [docs/features/](docs/features/) | Specs: library, playlists, analysis, smart fixes, duplicates, sync |
| [docs/formats/dj-formats.md](docs/formats/dj-formats.md) | Rekordbox, Serato, Traktor, Engine, VirtualDJ, Mixxx format notes |
| [docs/tasks/ROADMAP.md](docs/tasks/ROADMAP.md) | Milestones → epics with exit criteria (run `/next`) |
| [docs/TEAM.md](docs/TEAM.md) | Roles, cadence, Definition of Done |
| [docs/TESTING.md](docs/TESTING.md) | Release-gate testing (run `/gate`) |
| [docs/SECURITY.md](docs/SECURITY.md) | Threat model, Tauri hardening, parser safety |
| [docs/QUALITY.md](docs/QUALITY.md) | Zero-warning build config (Rust lints, TS strict, Biome, CI) |
| [docs/UX.md](docs/UX.md) | WCAG 2.2 AA, APG grid, platform conventions, i18n |
| [docs/adr/](docs/adr/) | Decisions: stack, safe sync, clean-room licensing, UI primitives (spike results), release plan |

Start: open Claude Code in this folder and run `/next`.

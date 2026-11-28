---
description: Implement the next unchecked task from the roadmap
---
1. Open `docs/tasks/ROADMAP.md`, take the first unchecked task (or the one in $ARGUMENTS).
2. Read ONLY the spec sections it references (PRD row, the feature doc, formats doc if sync).
3. Implement end-to-end (crate fn → tauri command → regenerate bindings → UI) following CLAUDE.md.
4. Verify: `cargo check --workspace`, `cargo clippy --workspace -- -D warnings`, `pnpm typecheck`. Fix until clean. Do not write tests.
5. If you made a judgment call on an ambiguous spec, add a `> NOTE:` line in that spec.
6. Tick the task box, commit `feat(<scope>): <summary>` with `Refs: <IDs>`.
7. Print a 3-line summary: what changed, what's stubbed, next task id.

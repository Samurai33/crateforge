---
description: Implement the next task of the current milestone's open epic
---
1. Open `docs/tasks/ROADMAP.md`. Current milestone = first one with unchecked epics. Take its first unchecked epic (or the epic in $ARGUMENTS). Find its GitHub issue (`gh api repos/{owner}/{repo}/issues?milestone=...&labels=epic`).
2. Branch `feat/<epic-slug>` from latest `main` (reuse it if it exists). Read ONLY the specs the epic references (PRD rows, feature doc, formats doc, SECURITY/UX sections touched).
3. Implement the next unfinished slice end-to-end (crate fn → tauri command + capability → `pnpm gen:bindings` → UI with i18n en + pt-BR). Commit per slice: `feat(<scope>): ... ` with `Refs: <IDs>, #<issue>`.
4. Verify: `pnpm check` — **zero warnings**. Do not write tests (release gate writes them).
5. When the epic is complete: run subagents `security-reviewer` and `ux-a11y-reviewer` on `git diff origin/main...HEAD`, fix blocking findings, tick the epic in ROADMAP.md, push, open a draft PR with `Closes #<issue>`.
6. Ambiguity → pick the simplest behavior consistent with the specs, add `> NOTE:` in the spec. Scope change → stop and tell the Tech Lead (main session).
7. Print: epic, what's done, what's left, next step.

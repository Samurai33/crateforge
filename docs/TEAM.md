# Team model — how we (humans + Claude) build this

One **Tech Lead** owns the plan; **area owners** build; **reviewers** gate. In Claude Code, each role is a
session mode or a subagent in `.claude/agents/`.

| Role | Owns | In Claude Code |
|---|---|---|
| **Tech Lead** | PRD, ADRs, milestones, scope cuts, exit criteria, merge decisions | Main session; only role that edits ADRs/PRD/ROADMAP |
| **Core/Platform** | `cf-core`, `cf-db`, `cf-jobs`, `src-tauri`, CI, security config | `/next` on platform epics |
| **Formats** | `cf-formats` (all DJ adapters), round-trip fixtures | `/next` on sync epics; reads `docs/formats/` |
| **Audio/DSP** | `cf-audio`, `cf-dedupe` matchers | `/next` on analysis/dupe epics |
| **UI/UX** | `src/`, the grid, design tokens, i18n | `/next` on UI epics; follows UX.md |
| **Security reviewer** | SECURITY.md compliance | subagent `security-reviewer` (read-only) |
| **UX/a11y reviewer** | UX.md + WCAG 2.2 AA compliance | subagent `ux-a11y-reviewer` (read-only) |

## Cadence
1. Work happens inside a **GitHub milestone** (= ADR-0005 release). Each milestone has 4–8 **epic issues**.
2. One epic = one branch = one PR (`feat/<epic-slug>`), squash-merged. Tasks inside the epic are commits.
3. Before opening the PR: `pnpm check` clean + run both reviewer subagents on the diff; fix blocking findings.
4. Milestone closes only when its **exit criteria** (in the milestone description) pass the release gate.
5. Scope changes go through the Tech Lead as an ADR update — never silently in code.

## Definition of Done (epic)
- Spec'd behavior implemented end-to-end (crate → command → UI), i18n keys en + pt-BR.
- `pnpm check` zero warnings on all 3 OS in CI.
- Security & UX reviewer: no blocking findings.
- Spec updated with any `> NOTE:` decisions; ROADMAP boxes ticked; epic issue closed by the PR.

# ADR-0004: React Aria Components as the UI primitive layer

**Status**: accepted · 2026-11-28 (supersedes "shadcn/ui" in the original CLAUDE.md)

## Context
The core of the app is an interactive data grid (track table, dupes table, diff tables) that must meet
WCAG 2.2 AA and the WAI-ARIA APG **grid** pattern (arrow-key cell/row navigation, type-ahead, selection
with Shift/Cmd, screen-reader announcements for sort). shadcn/ui (Radix) has excellent primitives but
**no grid/table interaction model**; we'd hand-roll the hardest a11y part.

## Decision
- **React Aria Components (RAC, Adobe)** for all interactive primitives: Table (with virtualizer), GridList,
  Tree (playlist sidebar), Menu, ComboBox (search autocomplete), Dialog, Popover, Tabs, Slider, DnD (`useDragAndDrop`), Toast.
  RAC handles focus management, keyboard, i18n (RTL, locale-aware), touch/pointer, and ARIA semantics.
- Styling: Tailwind v4 + our own design tokens (CSS variables) — shadcn-style look, our code.
- Table state (column order/visibility/sizing/sort model): TanStack Table (headless). Rendering: RAC Table.
- Virtualization: RAC `Virtualizer`. **T000 spike** measures it vs TanStack Virtual at 100k rows; if RAC
  can't hold 60 fps on WKWebView, use TanStack Virtual with our own APG grid keyboard handler (`src/lib/grid-a11y.ts`).

## Consequences
One accessibility model across the app; fewer custom keyboard bugs. RAC API is more verbose than shadcn — accepted.

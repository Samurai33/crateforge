# UI/UX standards

Targets: **WCAG 2.2 AA**, WAI-ARIA APG patterns, platform conventions (Apple HIG on mac, Fluent on Windows),
Nielsen heuristics. Verified at release gate with axe-core + manual VoiceOver/NVDA pass.

## 1. Principles (from COMMUNITY.md)
1. **Preview → apply → undo** instead of "Are you sure?". Confirm dialogs only for irreversible ops (Mirror sync, empty trash), and those require typing or a distinct destructive button label ("Delete 312 files"), never "OK".
2. **Never block.** Long ops run as jobs with progress, ETA, cancel; the app stays usable.
3. **Explain.** Every automatic decision shows "why" (dupe keeper criteria, cue confidence, sync change reason).
4. **Keyboard-first, mouse-friendly.** Everything reachable from the command palette (Cmd/Ctrl+K).
5. **Density for pros.** Compact (24 px rows) / comfortable (32 px) toggle; default compact.

## 2. Accessibility checklist (WCAG 2.2 AA)
- Contrast: text ≥ 4.5:1, large text/UI components & focus ring ≥ 3:1 — tokens validated in both themes (script `pnpm check:contrast`).
- **Color is never the only signal** (1.4.1): key colors also show the Camelot text; cue colors also have letters A–P; dupes "different" values get an icon + orange.
- Focus: always visible (2.4.7), not obscured by sticky headers/toasts (2.4.11), 2 px ring with offset.
- Target size ≥ 24×24 px (2.5.8) even in compact mode (row height 24, icons get padded hit areas).
- Dragging alternatives (2.5.7): every drag (reorder, add to playlist, move cue) has a keyboard/menu alternative.
- Grid: APG grid pattern — arrows move cell/row, Home/End, PgUp/PgDn, Ctrl+Home/End, type-ahead on sort column, Space toggles mark, Enter opens/plays, Shift/Cmd multi-select; `aria-rowcount` = total rows (virtualized), `aria-sort` on headers, live region announces "Sorted by BPM ascending, 12,430 tracks".
- `prefers-reduced-motion` respected (no animated waveforms scrolling smoothing, no toasts sliding). `prefers-color-scheme` → system theme default; `prefers-contrast: more` → high-contrast token set.
- Text resize to 200 % without loss (1.4.4) — rem units, layout reflows; app zoom Cmd/Ctrl +/−.
- Screen reader labels on icon buttons; waveform has a text alternative (duration, cue list) and keyboard seek.
- Consistent help (3.2.6): Help menu + `?` shortcut overlay in the same place everywhere.
- Accessible authentication (3.3.8): online provider logins via OAuth in system browser, paste allowed.

## 3. Platform conventions
- Native menu bar (Tauri menu API) with standard items (Edit → Undo/Redo/Cut/Copy/Paste/Select All; Window; Help). Native context menus for table rows.
> NOTE: custom menu items have no native accelerator. The webview already handles those shortcuts (`src/lib/shortcuts.ts`), and a native accelerator would steal the keys from text fields. Items show the shortcut hint only through the palette; clicking one emits the `MenuAction { id }` event and the UI runs the palette action with that id.
- Modifier: `Mod` = Cmd on mac, Ctrl elsewhere — defined once in `src/lib/shortcuts.ts`; shortcuts editable (SYS-05) with conflict detection.
- Window: remember size/position/maximized; mac traffic lights with overlay title bar; Windows Snap layouts work; min size 1024×640.
- Native file/folder pickers (dialog plugin, scoped), drag files from Finder/Explorer onto the app.
- System notifications only for finished long jobs when the window is not focused.

## 4. Layout
```
┌ Title/toolbar: search (query syntax + autocomplete) · job tray · settings ┐
│ Sidebar (Tree)     │ Main: table / dupes / sync / fixes  │ Inspector (resizable, collapsible) │
│ Library            │                                     │ Tags · Cues · File · Playlists ·   │
│ Incoming (badge)   │                                     │ History · Sync                     │
│ Playlists ▸        │                                     │                                    │
│ Quick Fixes (n)    │                                     │                                    │
│ Utilities · Sync   │                                     │                                    │
└ Player bar: waveform overview · transport · hot cues A–H · BPM/key ┘
```
- Empty states teach the next action (no library → "Import from Rekordbox / Serato / Traktor / Folder").
- Errors inline next to the cause, with a fix action; toasts only for transient success.
- Numbers formatted per locale (`Intl`), durations `m:ss`, BPM 2 decimals max.

## 5. Visual system
- Design tokens in `src/styles/tokens.css` (CSS variables): color (neutral, accent, success, warning, danger, info + 16 cue colors + Camelot wheel 24), spacing 4-px scale, radius, typography (Inter variable / system fallback, tabular numerals for numeric columns), elevation.
- Dark theme default (DJ booths), light & high-contrast variants. Icons: Lucide.
- Motion: 120–200 ms ease-out for panels; none for table updates.

## 6. i18n
English + **Português (Brasil)** from day one. `i18next` + `react-i18next`, ICU plurals, keys in `src/locales/{en,pt-BR}.json`. No string literals in components (Biome rule + review). RAC provides locale-aware date/number/collation.

## 7. Performance UX
Skeleton rows while loading windows; optimistic edits with rollback on error; input never debounced > 50 ms for search (results streaming).

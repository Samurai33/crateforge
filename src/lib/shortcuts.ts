import { useEffect } from 'react';

/** True on macOS-family platforms, where the primary modifier is Cmd (UX.md §3). */
export const IS_MAC = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

/** The platform's primary modifier: Cmd on mac, Ctrl elsewhere. */
export function isModKey(e: { metaKey: boolean; ctrlKey: boolean }): boolean {
  return IS_MAC ? e.metaKey : e.ctrlKey;
}

/** Canonical shortcut ids, e.g. `mod+k`, `mod+shift+z`. Displayed via `formatShortcut`. */
export type ShortcutId =
  | 'mod+k'
  | 'mod+f'
  | 'mod+i'
  | 'mod+e'
  | 'mod+z'
  | 'mod+shift+z'
  | 'space'
  | 'arrowleft'
  | 'arrowright'
  | 'shift+arrowleft'
  | 'shift+arrowright'
  | 'f2'
  /** Primary action of the open dialog (Import, Export). */
  | 'mod+enter'
  /** Rate the selection 0–5 stars. */
  | `alt+${0 | 1 | 2 | 3 | 4 | 5}`
  /** Color the selection (1–8 = palette order) or remove its color (0). */
  | `alt+shift+${0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8}`;

/**
 * Shortcuts without the primary modifier (player transport, LIB-05). They yield to whatever has
 * focus when that control uses the key itself: text fields, buttons, sliders, menus, dialogs.
 */
const PLAIN = new Set<ShortcutId>([
  'space',
  'arrowleft',
  'arrowright',
  'shift+arrowleft',
  'shift+arrowright',
]);
/** Space also works on a slider (sliders don't use it): click the waveform, then Space to play. */
const OWNS_SPACE =
  'input:not([type="range"]), textarea, select, button, a[href], [contenteditable="true"], [role="menu"], [role="listbox"], [role="dialog"], [role="columnheader"]';
const OWNS_PLAIN_KEYS =
  'input, textarea, select, button, a[href], [contenteditable="true"], [role="slider"], [role="menu"], [role="listbox"], [role="dialog"], [role="columnheader"]';

const KEY_LABEL: Record<string, [mac: string, other: string]> = {
  mod: ['⌘', 'Ctrl'],
  alt: ['⌥', 'Alt'],
  shift: ['⇧', 'Shift'],
  space: ['Space', 'Space'],
  arrowleft: ['←', '←'],
  arrowright: ['→', '→'],
  f2: ['F2', 'F2'],
  enter: ['↵', 'Enter'],
};
const ARIA_KEY: Record<string, string> = {
  mod: IS_MAC ? 'Meta' : 'Control',
  alt: 'Alt',
  shift: 'Shift',
  space: 'Space',
  arrowleft: 'ArrowLeft',
  arrowright: 'ArrowRight',
  f2: 'F2',
  enter: 'Enter',
};

export function formatShortcut(id: ShortcutId): string {
  return id
    .split('+')
    .map((part) => {
      const label = KEY_LABEL[part];
      return label ? label[IS_MAC ? 0 : 1] : part.toUpperCase();
    })
    .join(IS_MAC ? '' : '+');
}

/** `aria-keyshortcuts` syntax (Meta+K / Control+K), not the display form. */
export function ariaShortcut(id: ShortcutId): string {
  return id
    .split('+')
    .map((part) => ARIA_KEY[part] ?? part.toUpperCase())
    .join('+');
}

function matches(id: ShortcutId, e: KeyboardEvent): boolean {
  const parts = id.split('+');
  const key = parts[parts.length - 1];
  // Digits by physical key: Alt+1 types "¡" on a Mac keyboard, Shift+1 types "!".
  const pressed = /^\d$/.test(key ?? '')
    ? e.code.replace(/^(Digit|Numpad)/, '')
    : e.key === ' '
      ? 'space'
      : e.key.toLowerCase();
  return (
    isModKey(e) === parts.includes('mod') &&
    e.shiftKey === parts.includes('shift') &&
    e.altKey === parts.includes('alt') &&
    pressed === key
  );
}

/**
 * Global shortcuts (single registry, UX.md §3). Undo/redo are skipped while typing in a text
 * field so the field's own undo keeps working; plain-key shortcuts yield to the focused control
 * and to anything that already handled the key (e.g. Space marks a row in the grid).
 */
export function useShortcuts(handlers: Partial<Record<ShortcutId, () => void>>): void {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) {
        return;
      }
      const target = e.target instanceof Element ? e.target : null;
      const typing = target?.closest('input, textarea, [contenteditable="true"]') != null;
      for (const [id, handler] of Object.entries(handlers) as [ShortcutId, () => void][]) {
        if (!matches(id, e)) {
          continue;
        }
        if (typing && (id === 'mod+z' || id === 'mod+shift+z' || id.startsWith('alt+'))) {
          return;
        }
        // Rating/color, undo and F2 act on the library behind an open dialog: not from inside one.
        const inDialog = target?.closest('[role="dialog"], [role="alertdialog"]') != null;
        if (inDialog && (id === 'mod+z' || id === 'mod+shift+z' || id === 'f2' || id.startsWith('alt+'))) {
          return;
        }
        const owner = id === 'space' ? OWNS_SPACE : OWNS_PLAIN_KEYS;
        if (PLAIN.has(id) && target?.closest(owner) != null) {
          return;
        }
        e.preventDefault();
        handler();
        return;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [handlers]);
}

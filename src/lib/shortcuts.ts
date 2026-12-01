import { useEffect } from 'react';

/** True on macOS-family platforms, where the primary modifier is Cmd (UX.md §3). */
export const IS_MAC = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

/** The platform's primary modifier: Cmd on mac, Ctrl elsewhere. */
export function isModKey(e: { metaKey: boolean; ctrlKey: boolean }): boolean {
  return IS_MAC ? e.metaKey : e.ctrlKey;
}

/** Canonical shortcut ids, e.g. `mod+k`, `mod+shift+z`. Displayed via `formatShortcut`. */
export type ShortcutId = 'mod+k' | 'mod+f' | 'mod+i' | 'mod+z' | 'mod+shift+z';

export function formatShortcut(id: ShortcutId): string {
  return id
    .split('+')
    .map((part) => {
      if (part === 'mod') {
        return IS_MAC ? '⌘' : 'Ctrl';
      }
      if (part === 'shift') {
        return IS_MAC ? '⇧' : 'Shift';
      }
      return part.toUpperCase();
    })
    .join(IS_MAC ? '' : '+');
}

/** `aria-keyshortcuts` syntax (Meta+K / Control+K), not the display form. */
export function ariaShortcut(id: ShortcutId): string {
  return id
    .split('+')
    .map((part) =>
      part === 'mod' ? (IS_MAC ? 'Meta' : 'Control') : part === 'shift' ? 'Shift' : part.toUpperCase(),
    )
    .join('+');
}

function matches(id: ShortcutId, e: KeyboardEvent): boolean {
  const parts = id.split('+');
  const key = parts[parts.length - 1];
  return (
    isModKey(e) === parts.includes('mod') &&
    e.shiftKey === parts.includes('shift') &&
    !e.altKey &&
    e.key.toLowerCase() === key
  );
}

/**
 * Global shortcuts (single registry, UX.md §3). Undo/redo are skipped while typing in a text
 * field so the field's own undo keeps working.
 */
export function useShortcuts(handlers: Partial<Record<ShortcutId, () => void>>): void {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const typing = target?.closest('input, textarea, [contenteditable="true"]') !== null && target !== null;
      for (const [id, handler] of Object.entries(handlers) as [ShortcutId, () => void][]) {
        if (!matches(id, e)) {
          continue;
        }
        if (typing && (id === 'mod+z' || id === 'mod+shift+z')) {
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

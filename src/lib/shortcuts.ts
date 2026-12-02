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
  /** App zoom in / out / reset (WCAG 1.4.4). */
  | 'mod+='
  | 'mod+shift+='
  | 'mod+-'
  | 'mod+0'
  | 'mod+z'
  | 'mod+shift+z'
  | 'space'
  | 'arrowleft'
  | 'arrowright'
  | 'shift+arrowleft'
  | 'shift+arrowright'
  | 'f2'
  /** Type-to-filter tag popup for the selection (TAG-12). */
  | 't'
  /** Primary action of the open dialog (Import, Export). */
  | 'mod+enter'
  /** Rate the selection 0–5 stars. */
  | `alt+${0 | 1 | 2 | 3 | 4 | 5}`
  /** Color the selection (1–8 = palette order) or remove its color (0). */
  | `alt+shift+${0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8}`;

/** Function keys F1–F12 (allowed without a modifier). */
const FUNCTION_KEY = /^f([1-9]|1[0-2])$/;
/** Named keys allowed without a modifier (transport, navigation). */
const NAMED_KEYS = new Set([
  'space',
  'enter',
  'arrowleft',
  'arrowright',
  'arrowup',
  'arrowdown',
  'home',
  'end',
  'pageup',
  'pagedown',
  'backspace',
  'delete',
]);
const PUNCTUATION = new Set([',', '.', '/', '[', ']', '-', '=', ';', "'", '`', '\\']);
const MODIFIERS: readonly string[] = ['mod', 'alt', 'shift'];

/** Splits a combo (`mod+shift+z`) into modifiers and key; `null` when it is not in the grammar. */
export function parseCombo(combo: string): { mods: string[]; key: string } | null {
  const parts = combo.split('+');
  const key = parts.pop();
  if (!key || parts.some((p) => !MODIFIERS.includes(p)) || new Set(parts).size !== parts.length) {
    return null;
  }
  const isKey =
    /^[a-z0-9]$/.test(key) || FUNCTION_KEY.test(key) || NAMED_KEYS.has(key) || PUNCTUATION.has(key);
  return isKey ? { mods: parts, key } : null;
}

/** Why a combo cannot be a shortcut (`null` = fine): a plain letter or digit would break typing. */
export function comboProblem(combo: string): 'grammar' | 'needsModifier' | null {
  const parsed = parseCombo(combo);
  if (!parsed) {
    return 'grammar';
  }
  const hasMod = parsed.mods.includes('mod') || parsed.mods.includes('alt');
  const free = FUNCTION_KEY.test(parsed.key) || NAMED_KEYS.has(parsed.key);
  return hasMod || free ? null : 'needsModifier';
}

const CODE_PUNCTUATION: Record<string, string> = {
  Slash: '/',
  Comma: ',',
  Period: '.',
  Semicolon: ';',
  Quote: "'",
  BracketLeft: '[',
  BracketRight: ']',
  Minus: '-',
  Equal: '=',
  Backquote: '`',
  Backslash: '\\',
};

/**
 * The key of a press by physical position (digits, letters, punctuation), so Option+letter on a
 * Mac (`å`), Shift+/ (`?`) and non-US layouts resolve the same combo. Other keys use `e.key`.
 */
function keyOfEvent(e: KeyboardEvent): string {
  const digit = /^(?:Digit|Numpad)(\d)$/.exec(e.code);
  if (digit?.[1]) {
    return digit[1];
  }
  const letter = /^Key([A-Z])$/.exec(e.code);
  if (letter?.[1]) {
    return letter[1].toLowerCase();
  }
  const punct = CODE_PUNCTUATION[e.code];
  if (punct) {
    return punct;
  }
  return e.key === ' ' ? 'space' : e.key.toLowerCase();
}

/** Canonical combo for a key press (`mod+shift+z`); `null` for a lone modifier key. */
export function comboFromEvent(e: KeyboardEvent): string | null {
  if (['Control', 'Meta', 'Alt', 'Shift', 'AltGraph'].includes(e.key)) {
    return null;
  }
  const key = keyOfEvent(e);
  const mods = [isModKey(e) ? 'mod' : '', e.altKey ? 'alt' : '', e.shiftKey ? 'shift' : ''].filter(Boolean);
  return [...mods, key].join('+');
}

/** True for shortcuts that yield to the focused control (no Mod/Alt, not a function key). */
function isPlain(combo: string): boolean {
  const parsed = parseCombo(combo);
  return (
    parsed !== null &&
    !parsed.mods.includes('mod') &&
    !parsed.mods.includes('alt') &&
    !FUNCTION_KEY.test(parsed.key)
  );
}

/** Space also works on a slider (sliders don't use it): click the waveform, then Space to play. */
const OWNS_SPACE =
  'input:not([type="range"]), textarea, select, button, a[href], [contenteditable="true"], [role="menu"], [role="listbox"], [role="dialog"], [role="columnheader"]';
const OWNS_PLAIN_KEYS =
  'input, textarea, select, button, a[href], [contenteditable="true"], [role="slider"], [role="menu"], [role="listbox"], [role="dialog"], [role="columnheader"], [role="treegrid"]';

const KEY_LABEL: Record<string, [mac: string, other: string]> = {
  mod: ['⌘', 'Ctrl'],
  alt: ['⌥', 'Alt'],
  shift: ['⇧', 'Shift'],
  space: ['Space', 'Space'],
  arrowleft: ['←', '←'],
  arrowright: ['→', '→'],
  arrowup: ['↑', '↑'],
  arrowdown: ['↓', '↓'],
  pageup: ['Page Up', 'Page Up'],
  pagedown: ['Page Down', 'Page Down'],
  home: ['Home', 'Home'],
  end: ['End', 'End'],
  backspace: ['⌫', 'Backspace'],
  delete: ['⌦', 'Delete'],
  enter: ['↵', 'Enter'],
};
const ARIA_KEY: Record<string, string> = {
  mod: IS_MAC ? 'Meta' : 'Control',
  alt: 'Alt',
  shift: 'Shift',
  space: 'Space',
  arrowleft: 'ArrowLeft',
  arrowright: 'ArrowRight',
  arrowup: 'ArrowUp',
  arrowdown: 'ArrowDown',
  pageup: 'PageUp',
  pagedown: 'PageDown',
  home: 'Home',
  end: 'End',
  backspace: 'Backspace',
  delete: 'Delete',
  enter: 'Enter',
};

export function formatShortcut(id: string): string {
  return id
    .split('+')
    .map((part) => {
      const label = KEY_LABEL[part];
      return label ? label[IS_MAC ? 0 : 1] : part.toUpperCase();
    })
    .join(IS_MAC ? '' : '+');
}

/** `aria-keyshortcuts` syntax (Meta+K / Control+K), not the display form. */
export function ariaShortcut(id: string): string {
  return id
    .split('+')
    .map((part) => ARIA_KEY[part] ?? part.toUpperCase())
    .join('+');
}

function matches(combo: string, e: KeyboardEvent): boolean {
  const parsed = parseCombo(combo);
  if (!parsed) {
    return false;
  }
  // Letters, digits and punctuation by physical key: Alt+1 types "¡" and Alt+A "å" on a Mac.
  const pressed = keyOfEvent(e);
  return (
    isModKey(e) === parsed.mods.includes('mod') &&
    e.shiftKey === parsed.mods.includes('shift') &&
    e.altKey === parsed.mods.includes('alt') &&
    pressed === parsed.key
  );
}

/** Single-character plain keys (no Mod/Alt) bound right now; grid type-ahead can't start on them. */
const plainKeys = new Set<string>();

/** True when an app shortcut owns this plain key (e.g. `t` opens the tag picker). */
export function isPlainShortcutKey(e: KeyboardEvent): boolean {
  // Same physical-key resolution `useShortcuts` matches with (Option+letter, non-US layouts).
  return plainKeys.has(keyOfEvent(e));
}

/** One key combo bound to an action, with the places it must not fire. */
export interface ShortcutBinding {
  keys: string;
  run: () => void;
  /** Skip while typing in a text field so the field's own undo / alt-keys keep working. */
  skipTyping?: boolean;
  /** Skip from inside an open dialog (the action works on the library behind it). */
  skipDialog?: boolean;
}

/**
 * Global shortcuts (single registry, UX.md §3). Plain-key shortcuts yield to the focused control
 * and to anything that already handled the key (e.g. Space marks a row in the grid).
 */
export function useShortcuts(bindings: ShortcutBinding[]): void {
  useEffect(() => {
    plainKeys.clear();
    for (const b of bindings) {
      const parsed = parseCombo(b.keys);
      if (parsed && parsed.mods.length === 0 && parsed.key.length === 1) {
        plainKeys.add(parsed.key);
      }
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) {
        return;
      }
      const target = e.target instanceof Element ? e.target : null;
      const typing = target?.closest('input, textarea, [contenteditable="true"]') != null;
      const inDialog = target?.closest('[role="dialog"], [role="alertdialog"]') != null;
      for (const b of bindings) {
        if (!matches(b.keys, e)) {
          continue;
        }
        if ((typing && b.skipTyping) || (inDialog && b.skipDialog)) {
          return;
        }
        if (isPlain(b.keys) && target?.closest(b.keys === 'space' ? OWNS_SPACE : OWNS_PLAIN_KEYS) != null) {
          return;
        }
        e.preventDefault();
        b.run();
        return;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('keydown', onKey);
      plainKeys.clear();
    };
  }, [bindings]);
}

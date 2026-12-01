import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import {
  type AppSettings_Serialize as AppSettings,
  type AppSettingsInput,
  commands,
  type ShortcutOverride,
} from '../bindings';

export const SETTINGS_KEY = ['settings'] as const;

/** App settings (SYS-11), stored by the backend. */
export function useSettings() {
  return useQuery({ queryKey: SETTINGS_KEY, queryFn: () => commands.settingsGet() });
}

/** What the webview may write: everything except the DJ-app paths (picked natively). */
function toInput(s: AppSettings): AppSettingsInput {
  return {
    startScreen: s.startScreen,
    dateFormat: s.dateFormat,
    keyNotation: s.keyNotation,
    mixing: s.mixing,
    shortcuts: s.shortcuts,
  };
}

/**
 * Optimistic save: the cache changes at once, and rolls back (with `onError`) when the backend
 * refuses. Resolves to whether the change stuck.
 */
export function useSaveSettings(onError: (e: unknown) => void) {
  const queryClient = useQueryClient();
  return useCallback(
    async (patch: Partial<AppSettingsInput>): Promise<boolean> => {
      const prev = queryClient.getQueryData<AppSettings>(SETTINGS_KEY);
      if (!prev) {
        return false;
      }
      const next = { ...prev, ...patch };
      queryClient.setQueryData(SETTINGS_KEY, next);
      try {
        queryClient.setQueryData(SETTINGS_KEY, await commands.settingsSet(toInput(next)));
        return true;
      } catch (e) {
        queryClient.setQueryData(SETTINGS_KEY, prev);
        onError(e);
        return false;
      }
    },
    [onError, queryClient],
  );
}

/** Shortcut keys an action has: the user's override, else its built-in default. */
export function effectiveKeys(
  action: string,
  fallback: string | undefined,
  overrides: readonly ShortcutOverride[],
): string[] {
  const hit = overrides.find((o) => o.action === action);
  return hit ? hit.keys : fallback ? [fallback] : [];
}

/** Keys the app reserves (not rebindable, not assignable): palette, bar seek, dialog confirm, OS editing. */
export const RESERVED_KEYS = [
  'mod+k',
  'arrowleft',
  'arrowright',
  'mod+enter',
  // Clipboard, select-all, quit and close-window belong to the OS and the focused field.
  'mod+a',
  'mod+c',
  'mod+v',
  'mod+x',
  'mod+q',
  'mod+w',
] as const;

const LAST_VIEW_KEY = 'cf.lastView';

export function loadLastView(): string | null {
  try {
    return localStorage.getItem(LAST_VIEW_KEY);
  } catch {
    return null;
  }
}

export function saveLastView(view: string): void {
  try {
    localStorage.setItem(LAST_VIEW_KEY, view);
  } catch {
    // storage unavailable: "last used" falls back to the library
  }
}

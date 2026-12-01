import { create } from 'zustand';
import type { SortSpec } from '../bindings';

export type ThemePref = 'system' | 'dark' | 'light';
export type View = 'library' | 'incoming' | 'quickFixes' | 'duplicates' | 'sync';

interface UiState {
  view: View;
  search: string;
  sort: SortSpec | null;
  inspectorOpen: boolean;
  paletteOpen: boolean;
  theme: ThemePref;
  /** Message for the global polite live region (undo/redo results, errors). */
  status: string;
  setView: (view: View) => void;
  setSearch: (search: string) => void;
  setSort: (sort: SortSpec | null) => void;
  toggleInspector: () => void;
  setPaletteOpen: (open: boolean) => void;
  setTheme: (theme: ThemePref) => void;
  setStatus: (status: string) => void;
}

const THEME_KEY = 'cf.theme';

function storedTheme(): ThemePref {
  try {
    const v = localStorage.getItem(THEME_KEY);
    return v === 'dark' || v === 'light' ? v : 'system';
  } catch {
    return 'system';
  }
}

export function applyTheme(theme: ThemePref): void {
  if (theme === 'system') {
    delete document.documentElement.dataset.theme;
  } else {
    document.documentElement.dataset.theme = theme;
  }
}

/** UI-only state (CLAUDE.md: server state lives in TanStack Query / data hooks). */
export const useUi = create<UiState>()((set) => ({
  view: 'library',
  search: '',
  sort: null,
  inspectorOpen: true,
  paletteOpen: false,
  theme: storedTheme(),
  status: '',
  setView: (view) => set({ view }),
  setSearch: (search) => set({ search }),
  setSort: (sort) => set({ sort }),
  toggleInspector: () => set((s) => ({ inspectorOpen: !s.inspectorOpen })),
  setPaletteOpen: (paletteOpen) => set({ paletteOpen }),
  setTheme: (theme) => {
    try {
      localStorage.setItem(THEME_KEY, theme);
    } catch {
      // storage unavailable: preference lasts for this session only
    }
    applyTheme(theme);
    set({ theme });
  },
  setStatus: (status) => set({ status }),
}));

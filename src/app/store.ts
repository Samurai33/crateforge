import { create } from 'zustand';
import type { SortSpec } from '../bindings';

export type ThemePref = 'system' | 'dark' | 'light';
export type View = 'library' | 'incoming' | 'quickFixes' | 'duplicates' | 'sync';
/** Inspector tabs (LIB-06). */
export type InspectorTab = 'tags' | 'file' | 'cues' | 'playlists' | 'history' | 'sync';
/** App-level dialogs that more than one place can open. */
export type AppDialog = 'relocate' | 'remap' | 'bulkEdit' | 'findReplace' | 'manageTags' | null;

interface UiState {
  view: View;
  search: string;
  sort: SortSpec | null;
  inspectorOpen: boolean;
  paletteOpen: boolean;
  theme: ThemePref;
  /** Message for the global polite live region (undo/redo results, errors). */
  /** Message + nonce for the live region, so repeating the same message is re-announced. */
  status: { text: string; nonce: number };
  dialog: AppDialog;
  /** Matches from the last Relocate scan waiting for review (0 = none). */
  relocateReady: number;
  /** Selected grid positions (indexes into the current search/sort) and the list's size. */
  selection: number[];
  listTotal: number;
  inspectorTab: InspectorTab;
  setView: (view: View) => void;
  setSearch: (search: string) => void;
  setSort: (sort: SortSpec | null) => void;
  toggleInspector: () => void;
  setPaletteOpen: (open: boolean) => void;
  setTheme: (theme: ThemePref) => void;
  setStatus: (status: string) => void;
  setDialog: (dialog: AppDialog) => void;
  setRelocateReady: (count: number) => void;
  setSelection: (selection: number[], listTotal: number) => void;
  setInspectorTab: (tab: InspectorTab) => void;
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
  status: { text: '', nonce: 0 },
  dialog: null,
  relocateReady: 0,
  selection: [],
  listTotal: 0,
  inspectorTab: 'tags',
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
  setStatus: (text) => set((s) => ({ status: { text, nonce: s.status.nonce + 1 } })),
  setDialog: (dialog) => set({ dialog }),
  setRelocateReady: (relocateReady) => set({ relocateReady }),
  setSelection: (selection, listTotal) => set({ selection, listTotal }),
  setInspectorTab: (inspectorTab) => set({ inspectorTab }),
}));

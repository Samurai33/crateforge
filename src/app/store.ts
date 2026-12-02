import { create } from 'zustand';
import type { ColumnLayout, SavedView, SortSpec } from '../bindings';
import { listKeyOf, recalled, useViewMemory } from '../lib/viewMemory';

export type ThemePref = 'system' | 'dark' | 'light';
export type View =
  | 'home'
  | 'library'
  | 'incoming'
  | 'quickFixes'
  | 'genres'
  | 'artists'
  | 'customTags'
  | 'duplicates'
  | 'broken'
  | 'sync'
  | 'backups'
  | 'settings';
/** Every view, for validating a remembered one. */
export const VIEWS: readonly View[] = [
  'home',
  'library',
  'incoming',
  'quickFixes',
  'genres',
  'artists',
  'customTags',
  'duplicates',
  'broken',
  'sync',
  'backups',
  'settings',
];
/** Inspector tabs (LIB-06). */
export type InspectorTab = 'tags' | 'file' | 'cues' | 'playlists' | 'history' | 'sync';
/** App-level dialogs that more than one place can open. */
export type AppDialog =
  | 'relocate'
  | 'remap'
  | 'bulkEdit'
  | 'findReplace'
  | 'recipe'
  | 'manageTags'
  | 'tagPicker'
  | 'saveView'
  | 'reloadTags'
  | null;

interface UiState {
  view: View;
  /** The playlist, folder or smartlist shown in the library view (PL-01); `null` = whole library. */
  listId: number | null;
  /** Bumped after list changes that alter what the grid shows (membership, rules, order). */
  libraryVersion: number;
  search: string;
  /** Primary sort first (LIB-02 multi-sort, up to three levels). */
  sort: SortSpec[];
  /** Grid column order / visibility / widths (LIB-02); empty = defaults. */
  columns: ColumnLayout;
  inspectorOpen: boolean;
  paletteOpen: boolean;
  theme: ThemePref;
  /** Message + nonce for the global polite live region, so repeating a message re-announces it.
   *  `error`: also shown in the visible error bar (errors without a field to sit next to). */
  status: { text: string; nonce: number; error: boolean };
  /** F2 / "Edit track" asked for this track's title field; the field takes focus when it mounts.
   *  Tied to a track id so it can never fire later for another track. */
  titleFocusFor: number | null;
  dialog: AppDialog;
  /** Matches from the last Relocate scan waiting for review (0 = none). */
  relocateReady: number;
  /** Selected grid positions (indexes into the current search/sort) and the list's size. */
  selection: number[];
  listTotal: number;
  inspectorTab: InspectorTab;
  /** Settings section to scroll to and focus when the view opens (e.g. `shortcuts`). */
  settingsSection: string | null;
  setView: (view: View) => void;
  /** Shows a list in the library view (`null` = the whole library). */
  setList: (listId: number | null) => void;
  bumpLibrary: () => void;
  setSearch: (search: string) => void;
  setSort: (sort: SortSpec[]) => void;
  setColumns: (columns: ColumnLayout) => void;
  /** Saved view (LIB-03): its search, sort and columns at once. */
  applyView: (view: SavedView) => void;
  toggleInspector: () => void;
  setPaletteOpen: (open: boolean) => void;
  setTheme: (theme: ThemePref) => void;
  setStatus: (status: string) => void;
  /** Like `setStatus`, and visible until dismissed or replaced. */
  setError: (error: string) => void;
  clearError: () => void;
  requestTitleFocus: (trackId: number | null) => void;
  setDialog: (dialog: AppDialog) => void;
  setRelocateReady: (count: number) => void;
  setSelection: (selection: number[], listTotal: number) => void;
  setInspectorTab: (tab: InspectorTab) => void;
  /** Opens Settings, optionally at one section. */
  openSettings: (section?: string) => void;
}

const THEME_KEY = 'cf.theme';
const COLUMNS_KEY = 'cf.columns.library';
const EMPTY_LAYOUT: ColumnLayout = { order: [], hidden: [], widths: [] };

function storedTheme(): ThemePref {
  try {
    const v = localStorage.getItem(THEME_KEY);
    return v === 'dark' || v === 'light' ? v : 'system';
  } catch {
    return 'system';
  }
}

/** Last column layout (a UI preference, like the theme); malformed data falls back to defaults. */
function storedColumns(): ColumnLayout {
  try {
    const v = JSON.parse(localStorage.getItem(COLUMNS_KEY) ?? 'null') as Partial<ColumnLayout> | null;
    const strings = (a: unknown) =>
      Array.isArray(a) ? a.filter((x): x is string => typeof x === 'string') : [];
    return {
      order: strings(v?.order),
      hidden: strings(v?.hidden),
      widths: Array.isArray(v?.widths)
        ? v.widths.filter(
            (w): w is [string, number] =>
              Array.isArray(w) && typeof w[0] === 'string' && typeof w[1] === 'number',
          )
        : [],
    };
  } catch {
    return EMPTY_LAYOUT;
  }
}

function saveColumns(columns: ColumnLayout): void {
  try {
    localStorage.setItem(COLUMNS_KEY, JSON.stringify(columns));
  } catch {
    // storage unavailable: layout lasts for this session only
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
  listId: null,
  libraryVersion: 0,
  // The library list starts where it was left (LIB-18 per-list view memory).
  search: recalled(null).search,
  sort: recalled(null).sort,
  columns: storedColumns(),
  inspectorOpen: true,
  paletteOpen: false,
  theme: storedTheme(),
  status: { text: '', nonce: 0, error: false },
  titleFocusFor: null,
  dialog: null,
  relocateReady: 0,
  selection: [],
  listTotal: 0,
  inspectorTab: 'tags',
  settingsSection: null,
  setView: (view) => set((s) => (s.listId === null ? { view } : { view, listId: null, ...recalled(null) })),
  // A list comes back with the search and sort it had (LIB-18); a new one starts in its own order:
  // manual for playlists (no sort), no search carried over.
  setList: (listId) => set({ view: 'library', listId, ...recalled(listId) }),
  bumpLibrary: () => set((s) => ({ libraryVersion: s.libraryVersion + 1 })),
  setSearch: (search) =>
    set((s) => {
      useViewMemory.getState().remember(listKeyOf(s.listId), { search });
      return { search };
    }),
  setSort: (sort) =>
    set((s) => {
      const next = sort.slice(0, 3);
      useViewMemory.getState().remember(listKeyOf(s.listId), { sort: next });
      return { sort: next };
    }),
  setColumns: (columns) => {
    saveColumns(columns);
    set({ columns });
  },
  applyView: (view) => {
    saveColumns(view.columns);
    useViewMemory.getState().remember(listKeyOf(null), { search: view.search, sort: view.sort.slice(0, 3) });
    set({
      view: 'library',
      listId: null,
      search: view.search,
      sort: view.sort.slice(0, 3),
      columns: view.columns,
    });
  },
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
  setStatus: (text) => set((s) => ({ status: { text, nonce: s.status.nonce + 1, error: false } })),
  setError: (text) => set((s) => ({ status: { text, nonce: s.status.nonce + 1, error: true } })),
  clearError: () => set((s) => ({ status: { ...s.status, error: false } })),
  requestTitleFocus: (titleFocusFor) => set({ titleFocusFor }),
  setDialog: (dialog) => set({ dialog }),
  setRelocateReady: (relocateReady) => set({ relocateReady }),
  setSelection: (selection, listTotal) => set({ selection, listTotal }),
  setInspectorTab: (inspectorTab) => set({ inspectorTab }),
  openSettings: (section) =>
    set((s) => ({
      view: 'settings',
      listId: null,
      settingsSection: section ?? null,
      ...(s.listId === null ? {} : recalled(null)),
    })),
}));

import { create } from 'zustand';
import type { SortSpec } from '../bindings';

/** What the track browser remembers per list (LIB-18). */
export interface ViewMemory {
  search: string;
  sort: SortSpec[];
  scrollTop: number;
  /** Focused track and its grid position; the position is only trusted while the id still matches. */
  focusedId: number | null;
  focusedIndex: number;
  /** Last touched (epoch ms), for the LRU cap. */
  at: number;
}

const STORAGE_KEY = 'cf.viewMemory';
export const MAX_REMEMBERED_LISTS = 200;

/** Memory key of a list: the whole library, or a playlist / folder / smartlist by id. */
export const listKeyOf = (listId: number | null): string => (listId === null ? 'library' : `list:${listId}`);

const EMPTY: ViewMemory = { search: '', sort: [], scrollTop: 0, focusedId: null, focusedIndex: 0, at: 0 };

const num = (v: unknown, fallback: number) => (typeof v === 'number' && Number.isFinite(v) ? v : fallback);

function load(): Record<string, ViewMemory> {
  try {
    const raw = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null') as unknown;
    if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
      return {};
    }
    const out: Record<string, ViewMemory> = {};
    for (const [key, v] of Object.entries(raw as Record<string, Partial<ViewMemory> | null>)) {
      if (!v || typeof v !== 'object') {
        continue;
      }
      const sort = Array.isArray(v.sort)
        ? v.sort
            .filter(
              (s): s is SortSpec =>
                typeof s === 'object' &&
                s !== null &&
                typeof s.column === 'string' &&
                typeof s.descending === 'boolean',
            )
            .slice(0, 3)
        : [];
      out[key] = {
        search: typeof v.search === 'string' ? v.search : '',
        sort,
        scrollTop: Math.max(0, num(v.scrollTop, 0)),
        focusedId: typeof v.focusedId === 'number' ? v.focusedId : null,
        focusedIndex: Math.max(0, num(v.focusedIndex, 0)),
        at: num(v.at, 0),
      };
    }
    return out;
  } catch {
    return {};
  }
}

let timer: ReturnType<typeof setTimeout> | undefined;
function persistSoon(entries: Record<string, ViewMemory>): void {
  clearTimeout(timer);
  timer = setTimeout(() => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(entries));
    } catch {
      // storage unavailable: memory lasts for this session only
    }
  }, 300);
}

interface ViewMemoryState {
  entries: Record<string, ViewMemory>;
  /** Merges `patch` into the list's memory (creating it) and evicts the least recently used. */
  remember: (key: string, patch: Partial<Omit<ViewMemory, 'at'>>) => void;
}

/** Per-list view memory (LIB-18): UI state kept locally, at most 200 lists. */
export const useViewMemory = create<ViewMemoryState>()((set) => ({
  entries: load(),
  remember: (key, patch) =>
    set((s) => {
      const entries = { ...s.entries, [key]: { ...(s.entries[key] ?? EMPTY), ...patch, at: Date.now() } };
      const keys = Object.keys(entries);
      if (keys.length > MAX_REMEMBERED_LISTS) {
        keys.sort((a, b) => (entries[a]?.at ?? 0) - (entries[b]?.at ?? 0));
        for (const k of keys.slice(0, keys.length - MAX_REMEMBERED_LISTS)) {
          delete entries[k];
        }
      }
      persistSoon(entries);
      return { entries };
    }),
}));

/** The remembered search and sort of a list (empty when none). */
export function recalled(listId: number | null): { search: string; sort: SortSpec[] } {
  const m = useViewMemory.getState().entries[listKeyOf(listId)];
  return { search: m?.search ?? '', sort: m?.sort ?? [] };
}

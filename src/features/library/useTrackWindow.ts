import { useCallback, useEffect, useRef, useState } from 'react';
import {
  commands,
  type ListSource,
  type SortSpec,
  type TrackRow_Serialize as TrackRow,
} from '../../bindings';
import { toApiError } from '../../lib/api';

const PAGE = 200;
/** Pages kept in memory (~2.4k rows): the UI never holds the whole library (ADR-0004). */
const MAX_PAGES = 12;

export interface TrackWindow {
  total: number | undefined;
  /** Tracks in the whole library whose file is missing (LIB-08). */
  missing: number;
  /** Total duration of the rows matching the query, in ms (status bar). */
  totalDurationMs: number | null;
  getRow: (index: number) => TrackRow | undefined;
  onRangeChange: (start: number, end: number) => void;
  error: string | undefined;
  /** Bump to refetch (e.g. after undo/redo or an import job). */
  refresh: () => void;
}

/**
 * Windowed data source for the track grid: fetches 200-row pages on demand, keeps an LRU of
 * pages, and starts over when the search or sort changes.
 */
export function useTrackWindow(search: string, sort: SortSpec[], listId: number | null): TrackWindow {
  const pages = useRef(new Map<number, TrackRow[]>());
  const inflight = useRef(new Set<number>());
  const generation = useRef(0);
  const [total, setTotal] = useState<number | undefined>(undefined);
  const [missing, setMissing] = useState(0);
  const [totalDurationMs, setTotalDurationMs] = useState<number | null>(null);
  const [error, setError] = useState<string | undefined>(undefined);
  const [, setVersion] = useState(0);
  const [epoch, setEpoch] = useState(0);

  const load = useCallback(
    async (page: number) => {
      if (pages.current.has(page) || inflight.current.has(page)) {
        return;
      }
      const gen = generation.current;
      inflight.current.add(page);
      try {
        const result = await commands.libraryPage({
          offset: page * PAGE,
          limit: PAGE,
          sort,
          search: search.trim() === '' ? null : search,
          source: sourceOf(listId),
        });
        if (gen !== generation.current) {
          return; // a newer query started meanwhile
        }
        pages.current.set(page, result.rows);
        while (pages.current.size > MAX_PAGES) {
          const oldest = pages.current.keys().next().value;
          if (oldest === undefined) {
            break;
          }
          pages.current.delete(oldest);
        }
        setTotal(result.total);
        setMissing(result.missing);
        setTotalDurationMs(result.totalDurationMs);
        setError(undefined);
        setVersion((v) => v + 1);
      } catch (e) {
        if (gen === generation.current) {
          setError(toApiError(e).code);
        }
      } finally {
        inflight.current.delete(page);
      }
    },
    [search, sort, listId],
  );

  // New query → drop everything and fetch the first page.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `epoch` is the explicit refresh trigger
  useEffect(() => {
    generation.current += 1;
    pages.current.clear();
    inflight.current.clear();
    void load(0);
  }, [load, epoch]);

  const getRow = useCallback((index: number) => {
    const page = pages.current.get(Math.floor(index / PAGE));
    return page?.[index % PAGE];
  }, []);

  const onRangeChange = useCallback(
    (start: number, end: number) => {
      for (let p = Math.floor(start / PAGE); p <= Math.floor(end / PAGE); p++) {
        const cached = pages.current.get(p);
        if (cached) {
          // refresh LRU position
          pages.current.delete(p);
          pages.current.set(p, cached);
        } else {
          void load(p);
        }
      }
    },
    [load],
  );

  const refresh = useCallback(() => setEpoch((e) => e + 1), []);

  return { total, missing, totalDurationMs, getRow, onRangeChange, error, refresh };
}

/** The query source for a list id (`null` = whole library). */
export function sourceOf(listId: number | null): ListSource {
  return listId === null ? { kind: 'library' } : { kind: 'list', id: listId };
}

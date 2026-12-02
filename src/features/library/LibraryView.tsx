import { useQueryClient } from '@tanstack/react-query';
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Bookmark,
  FolderInput,
  Library,
  ListPlus,
  Minus,
  SlidersHorizontal,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TrackColumn, type TrackRow_Serialize as TrackRow } from '../../bindings';
import { foldForTypeAhead, Grid, type GridSort } from '../../components/grid/Grid';
import { toApiError } from '../../lib/api';
import { formatCount, formatTotalDuration } from '../../lib/format';
import { freeTextTerms } from '../../lib/highlight';
import { useSettings } from '../../lib/settings';
import { isModKey } from '../../lib/shortcuts';
import { listKeyOf, useViewMemory, type ViewMemory } from '../../lib/viewMemory';
import { targetIds, toRanges } from '../edit/shared';
import { useFileActions } from '../files/api';
import { usePlayerActions } from '../player/api';
import { usePlayer } from '../player/store';
import { useListAction, useLists } from '../playlists/api';
import { TRACKS_TYPE } from '../playlists/components/PlaylistTree';
import { useListUi } from '../playlists/store';
import { resolvedLayout, useColumnCatalog, visibleColumns } from './columns';
import { ColumnsMenu } from './components/ColumnsMenu';
import { FiltersBar } from './components/FiltersBar';
import { useImportFolder } from './useImport';
import { sourceOf, useTrackWindow } from './useTrackWindow';

interface Props {
  onSelectTrack: (track: TrackRow | undefined, count: number) => void;
  refreshToken: number;
}

/** The track browser (LIB-02): virtualized grid over a windowed, server-sorted query. */
export function LibraryView({ onSelectTrack, refreshToken }: Props) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const search = useUi((s) => s.search);
  const sort = useUi((s) => s.sort);
  const listId = useUi((s) => s.listId);
  const setSort = useUi((s) => s.setSort);
  const setStatus = useUi((s) => s.setStatus);
  const setDialog = useUi((s) => s.setDialog);
  const data = useTrackWindow(search, sort, listId);
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [activeIndex, setActiveIndex] = useState<number | undefined>(undefined);
  const { refresh, getRow } = data;
  const player = usePlayerActions();

  const libraryVersion = useUi((s) => s.libraryVersion);
  useEffect(() => {
    if (refreshToken > 0 || libraryVersion > 0) {
      refresh();
    }
  }, [refreshToken, libraryVersion, refresh]);

  // New query → clear the selection (indexes refer to the old order).
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset on query change only
  useEffect(() => {
    setSelection(new Set());
    setActiveIndex(undefined);
  }, [search, sort, listId]);

  // Bulk edit / find & replace act on the selection (positions in this search + sort).
  const setSelectionInStore = useUi((s) => s.setSelection);
  const total0 = data.total ?? 0;
  useEffect(() => {
    setSelectionInStore([...selection], total0);
  }, [selection, total0, setSelectionInStore]);

  // The inspector follows the focused row, and updates when that row's window finishes loading.
  const activeTrack = activeIndex === undefined ? undefined : data.getRow(activeIndex);
  useEffect(() => {
    onSelectTrack(activeTrack, selection.size);
  }, [activeTrack, selection.size, onSelectTrack]);

  // Cell extras: search matches (LIB-18) and the key loaded in the player (compatible-key pill).
  const terms = useMemo(() => freeTextTerms(search), [search]);
  const playingKey = usePlayer((s) => s.nowPlaying?.key ?? null);
  const mixing = useSettings().data?.mixing ?? 'harmonic';
  const cellContext = useMemo(() => ({ terms, playingKey, mixing }), [terms, playingKey, mixing]);
  const catalog = useColumnCatalog(cellContext);
  const layout = useUi((s) => s.columns);
  const setColumns = useUi((s) => s.setColumns);
  const columns = useMemo(() => visibleColumns(catalog, layout), [catalog, layout]);
  const queryClient = useQueryClient();

  const onSortChange = useCallback(
    (list: GridSort[]) => {
      setSort(list.map((s) => ({ column: s.columnId as TrackColumn, descending: s.descending })));
      if (list.length === 0) {
        return;
      }
      // "Sorted by BPM ascending, then Artist descending. 12,430 tracks" — one message per locale.
      const levels = list.map((s) =>
        t(s.descending ? 'grid.levelDesc' : 'grid.levelAsc', {
          column: catalog.find((c) => c.id === s.columnId)?.header ?? '',
        }),
      );
      const total = data.total ?? 0;
      setStatus(
        t('grid.sorted', {
          levels: new Intl.ListFormat(locale, { type: 'unit', style: 'long' }).format(levels),
          count: total,
          formatted: formatCount(total, locale),
        }),
      );
    },
    [catalog, data.total, locale, setSort, setStatus, t],
  );
  const onSortLimit = useCallback(
    (max: number) => setStatus(t('grid.sortLimit', { count: max })),
    [setStatus, t],
  );
  const sortLevelLabel = useCallback(
    (level: number, descending: boolean) =>
      t(descending ? 'grid.sortLevelDesc' : 'grid.sortLevelAsc', { level }),
    [t],
  );

  const onColumnResize = useCallback(
    (id: string, width: number) => {
      const current = useUi.getState().columns;
      const base =
        current.order.length > 0
          ? current
          : (() => {
              const r = resolvedLayout(catalog, current);
              return { order: r.order, hidden: [...r.hidden], widths: current.widths };
            })();
      setColumns({ ...base, widths: [...base.widths.filter(([c]) => c !== id), [id, Math.round(width)]] });
    },
    [catalog, setColumns],
  );

  // In-place editing (F2 on an editable cell): same validation and undo as the inspector.
  const onCellEdit = useCallback(
    async (index: number, columnId: string, value: string) => {
      const row = getRow(index);
      const field = catalog.find((c) => c.id === columnId)?.editField;
      if (!row || row.id === null || !field) {
        return undefined;
      }
      try {
        await commands.trackEdit([row.id], field, value.trim() === '' ? null : value);
      } catch (e) {
        const code = toApiError(e).code;
        // Shown next to the editor (role="alert") by the grid.
        return code === 'invalid_input'
          ? t(`edit.invalid.${field}`, { defaultValue: t('edit.invalid.generic') })
          : t(`errors.${code}`);
      }
      refresh();
      void queryClient.invalidateQueries({ queryKey: ['track', row.id] });
      setStatus(t('edit.saved', { field: catalog.find((c) => c.id === columnId)?.header ?? '' }));
      return undefined;
    },
    [catalog, getRow, queryClient, refresh, setStatus, t],
  );
  // ---- per-list view memory (LIB-18): scroll offset and focused row; search/sort live in the store ----
  const remember = useViewMemory((s) => s.remember);
  const listKey = listKeyOf(listId);
  const listKeyRef = useRef(listKey);
  listKeyRef.current = listKey;
  const [toRestore, setToRestore] = useState<ViewMemory | null>(null);
  const [restore, setRestore] = useState<{ top: number; active: number; nonce: number } | undefined>(
    undefined,
  );
  // The list changed (or the view mounted): fetch what we remembered of it.
  useEffect(() => {
    const m = useViewMemory.getState().entries[listKey];
    setToRestore(m && (m.scrollTop > 0 || m.focusedId !== null) ? m : null);
  }, [listKey]);
  const total1 = data.total;
  const wantedIndex =
    toRestore && total1 !== undefined && total1 > 0
      ? Math.min(toRestore.focusedIndex, total1 - 1)
      : undefined;
  const wantedRow = wantedIndex === undefined ? undefined : getRow(wantedIndex);
  const { onRangeChange } = data;
  useEffect(() => {
    if (!toRestore || wantedIndex === undefined) {
      return;
    }
    if (toRestore.focusedId !== null && wantedRow === undefined) {
      onRangeChange(wantedIndex, wantedIndex); // fetch that window first, then decide
      return;
    }
    const sameRow = toRestore.focusedId !== null && wantedRow?.id === toRestore.focusedId;
    setRestore((r) => ({
      top: toRestore.scrollTop,
      active: sameRow ? wantedIndex : -1,
      nonce: (r?.nonce ?? 0) + 1,
    }));
    setToRestore(null);
  }, [onRangeChange, toRestore, wantedIndex, wantedRow]);
  const scrollTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const onScrollTop = useCallback(
    (top: number) => {
      if (toRestore) {
        return; // still restoring: don't overwrite what we are about to apply
      }
      const key = listKeyRef.current;
      clearTimeout(scrollTimer.current);
      scrollTimer.current = setTimeout(() => remember(key, { scrollTop: Math.round(top) }), 150);
    },
    [remember, toRestore],
  );
  useEffect(() => () => clearTimeout(scrollTimer.current), []);
  const onActiveRemember = useCallback(
    (index: number) => {
      const row = getRow(index);
      if (row?.id != null) {
        remember(listKeyRef.current, { focusedId: row.id, focusedIndex: index });
      }
    },
    [getRow, remember],
  );
  const onSelectionChange = useCallback(
    (next: Set<number>, index: number) => {
      setSelection(next);
      setActiveIndex(index);
      onActiveRemember(index);
    },
    [onActiveRemember],
  );
  const onActiveChange = useCallback(
    (index: number) => {
      setActiveIndex(index);
      onActiveRemember(index);
    },
    [onActiveRemember],
  );

  // Enter / double-click plays the row (UX.md §2: Enter opens/plays).
  const onActivate = useCallback(
    (index: number) => {
      const row = getRow(index);
      if (row) {
        player.play(row);
      }
    },
    [getRow, player],
  );

  const total = data.total ?? 0;
  const gridSort = sort.map((s) => ({ columnId: s.column, descending: s.descending }));

  // ---- list mode (PL-01): the grid shows a playlist, folder or smartlist ----
  const lists = useLists();
  const current = listId === null ? undefined : lists.data?.find((n) => n.id === listId);
  const openListDialog = useListUi((s) => s.open);
  const listAction = useListAction();
  const [focusRow, setFocusRow] = useState({ index: 0, nonce: 0 });
  const isPlaylist = current?.kind === 'playlist';
  // Manual order: a playlist with no sort and no search; only then rows = entries in order.
  const manualOrder = isPlaylist && sort.length === 0 && search.trim() === '';
  const query = useCallback(
    () => ({
      offset: 0,
      limit: 1,
      sort,
      search: search.trim() === '' ? null : search,
      source: sourceOf(listId),
    }),
    [listId, search, sort],
  );
  const selectedEntries = useCallback(async () => {
    const ranges = toRanges([...selection]);
    return ranges.length === 0 ? [] : commands.listEntriesAt(query(), ranges);
  }, [query, selection]);
  const removeEntries = useCallback(async () => {
    if (!isPlaylist || listId === null || selection.size === 0) {
      return;
    }
    const entries = await selectedEntries();
    const removed = await listAction(
      () => commands.listRemoveEntries(listId, entries),
      t('lists.removed', { count: entries.length, formatted: formatCount(entries.length, locale) }),
    );
    if (removed !== undefined) {
      setSelection(new Set());
    }
  }, [isPlaylist, listAction, listId, locale, selectedEntries, selection.size, t]);
  const moveEntries = useCallback(
    async (delta: -1 | 1) => {
      if (!manualOrder || listId === null || selection.size === 0) {
        return;
      }
      const positions = [...selection].sort((a, b) => a - b);
      const first = positions[0] ?? 0;
      const last = positions[positions.length - 1] ?? 0;
      if ((delta < 0 && first === 0) || (delta > 0 && last >= total - 1)) {
        setStatus(t(delta < 0 ? 'lists.atTop' : 'lists.atBottom'));
        return;
      }
      const before = delta < 0 ? first - 1 : last + 2;
      const done = await listAction(() => commands.listMoveEntries(listId, positions, before));
      if (done !== undefined) {
        // The block moved as one: keep it selected at its new place.
        const start = delta < 0 ? first - 1 : first + 1;
        setSelection(new Set(positions.map((_, i) => start + i)));
        setFocusRow((f) => ({ index: start, nonce: f.nonce + 1 }));
        setStatus(
          t('lists.movedTo', {
            position: formatCount(start + 1, locale),
            total: formatCount(total, locale),
          }),
        );
      }
    },
    [listAction, listId, manualOrder, selection, setStatus, t, total, locale],
  );
  // Delete removes from the playlist; Alt+↑/↓ moves the selection (manual order only).
  const onListKeys = (e: React.KeyboardEvent) => {
    if (!isPlaylist || e.target instanceof HTMLInputElement) {
      return;
    }
    if (e.key === 'Delete' || (e.key === 'Backspace' && isModKey(e))) {
      e.preventDefault();
      e.stopPropagation();
      void removeEntries();
    } else if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      e.stopPropagation();
      if (!manualOrder) {
        setStatus(t('lists.manualOrderHint'));
        return;
      }
      void moveEntries(e.key === 'ArrowUp' ? -1 : 1);
    }
  };
  // Type-ahead on the sort column (UX.md §2): the backend finds the first row whose column starts
  // with the prefix under the current sort/filter (works for numbers too, not only loaded pages).
  // If the command fails, fall back to scanning the loaded pages.
  const onTypeAhead = useCallback(
    async (prefix: string, columnId: string): Promise<number | null> => {
      try {
        return await commands.libraryTypeAhead(query(), columnId as TrackColumn, prefix);
      } catch {
        const field = columnId.replace(/_([a-z])/g, (_, c: string) => c.toUpperCase());
        const needle = foldForTypeAhead(prefix);
        for (let i = 0; i < total; i++) {
          const value = (getRow(i) as Record<string, unknown> | undefined)?.[field];
          if (typeof value === 'string' && foldForTypeAhead(value).startsWith(needle)) {
            return i;
          }
        }
        return null;
      }
    },
    [getRow, total, query],
  );
  const typeAheadMessage = useCallback(
    (prefix: string, index: number | null) =>
      index === null
        ? t('library.typeAheadNone', { prefix })
        : t('library.typeAheadFound', { prefix, row: formatCount(index + 1, locale) }),
    [t, locale],
  );
  // Dragging rows carries their grid positions; the drop target resolves them to tracks.
  const onRowDragStart = useCallback(
    (index: number, e: React.DragEvent) => {
      const rows = selection.has(index) ? [...selection] : [index];
      e.dataTransfer.setData(TRACKS_TYPE, JSON.stringify({ ranges: toRanges(rows) }));
      e.dataTransfer.setData(
        'text/plain',
        t('lists.dragTracks', { count: rows.length, formatted: formatCount(rows.length, locale) }),
      );
      e.dataTransfer.effectAllowed = 'copy';
    },
    [locale, selection, t],
  );
  // Palette: the same entry actions as the header buttons and keys.
  const setEntryActions = useListUi((s) => s.setEntryActions);
  useEffect(() => {
    setEntryActions(
      isPlaylist
        ? {
            remove: () => void removeEntries(),
            moveUp: () => void moveEntries(-1),
            moveDown: () => void moveEntries(1),
          }
        : null,
    );
    return () => setEntryActions(null);
  }, [isPlaylist, moveEntries, removeEntries, setEntryActions]);
  const headerBtn =
    'flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';

  return (
    <section aria-labelledby="library-heading" className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-3 px-3 py-2">
        <h1 id="library-heading" className="font-semibold text-base">
          {current?.name ?? t('nav.library')}
        </h1>
        <span className="flex-1" />
        {isPlaylist && (
          <>
            <Button
              aria-keyshortcuts="Alt+ArrowUp"
              isDisabled={!manualOrder || selection.size === 0}
              onPress={() => void moveEntries(-1)}
              className={headerBtn}
            >
              <ArrowUp aria-hidden="true" size={14} />
              {t('lists.moveUp')}
            </Button>
            <Button
              aria-keyshortcuts="Alt+ArrowDown"
              isDisabled={!manualOrder || selection.size === 0}
              onPress={() => void moveEntries(1)}
              className={headerBtn}
            >
              <ArrowDown aria-hidden="true" size={14} />
              {t('lists.moveDown')}
            </Button>
            <Button
              aria-keyshortcuts="Delete"
              isDisabled={selection.size === 0}
              onPress={() => void removeEntries()}
              className={headerBtn}
            >
              <Minus aria-hidden="true" size={14} />
              {t('lists.removeFromPlaylist')}
            </Button>
          </>
        )}
        {current?.kind === 'smart' && current.id !== null && (
          <Button
            onPress={() =>
              void listAction(() => commands.listRules(current.id ?? 0)).then(
                (rules) =>
                  rules &&
                  openListDialog({
                    kind: 'rules',
                    id: current.id ?? 0,
                    name: current.name,
                    parent: current.parent,
                    rules,
                  }),
              )
            }
            className={headerBtn}
          >
            <SlidersHorizontal aria-hidden="true" size={14} />
            {t('smart.edit')}
          </Button>
        )}
        <Button onPress={() => openListDialog({ kind: 'addTo' })} className={headerBtn}>
          <ListPlus aria-hidden="true" size={14} />
          {t('lists.addTo')}
        </Button>
        <ColumnsMenu catalog={catalog} />
        <Button
          onPress={() => setDialog('saveView')}
          className="flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
        >
          <Bookmark aria-hidden="true" size={14} />
          {t('views.save')}
        </Button>
      </header>
      <FiltersBar />
      {data.missing > 0 && <MissingBanner count={data.missing} />}
      {data.error && (
        <p role="alert" className="mx-3 mb-2 rounded-md border border-danger px-3 py-2 text-danger">
          {t(`errors.${data.error}`)}
        </p>
      )}
      {isPlaylist && !manualOrder && (
        <p className="mx-3 mb-2 text-fg-muted text-xs">{t('lists.manualOrderHint')}</p>
      )}
      <div className="min-h-0 flex-1 border-border border-t" onKeyDownCapture={onListKeys}>
        <Grid
          label={t('library.gridLabel')}
          rowCount={total}
          columns={columns}
          getRow={data.getRow}
          onRangeChange={data.onRangeChange}
          sort={gridSort}
          onSortChange={onSortChange}
          onSortLimit={onSortLimit}
          sortLevelLabel={sortLevelLabel}
          onColumnResize={onColumnResize}
          onCellEdit={onCellEdit}
          selection={selection}
          onSelectionChange={onSelectionChange}
          onActiveChange={onActiveChange}
          restore={restore}
          onScrollTop={onScrollTop}
          onActivate={onActivate}
          onRowDragStart={onRowDragStart}
          onTypeAhead={onTypeAhead}
          typeAheadMessage={typeAheadMessage}
          focusRow={focusRow}
          loadingLabel={t('app.loading')}
          resetKey={`${listId ?? ''}\u0000${search}\u0000${JSON.stringify(sort)}`}
          empty={
            data.total === undefined ? (
              <p className="px-3 py-4 text-fg-muted">{t('app.loading')}</p>
            ) : (
              <EmptyLibrary searching={search.trim() !== ''} />
            )
          }
        />
      </div>
      <StatusBar
        name={current?.name ?? t('nav.library')}
        total={data.total}
        durationMs={data.totalDurationMs}
        selected={selection.size}
      />
    </section>
  );
}

/**
 * List name · n selected / total · total duration (and the selection's when more than one is
 * selected). The count is the only live part; the selection is announced by the grid itself.
 */
function StatusBar({
  name,
  total,
  durationMs,
  selected,
}: {
  name: string;
  total: number | undefined;
  durationMs: number | null;
  selected: number;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const selection = useUi((s) => s.selection);
  const [selectedMs, setSelectedMs] = useState<number | null>(null);
  // Debounced, and only when the selection changes: ids of a big selection are not free.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `selection` (the store's copy) is the trigger
  useEffect(() => {
    if (selected < 2) {
      setSelectedMs(null);
      return;
    }
    let stale = false;
    const timer = setTimeout(() => {
      targetIds(false)
        .then((ids) => (ids.length > 0 ? commands.tracksDuration(ids) : null))
        .then(
          (ms) => !stale && setSelectedMs(ms),
          () => !stale && setSelectedMs(null),
        );
    }, 150);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [selection, selected]);
  const fmt = (n: number) => formatCount(n, locale);
  return (
    <footer className="flex flex-wrap items-center gap-x-4 gap-y-0.5 border-border border-t px-3 py-1 text-fg-muted text-xs">
      <span className="truncate font-semibold">{name}</span>
      <span>
        {total === undefined
          ? t('app.loading')
          : t('library.statusSelection', { selected: fmt(selected), total: fmt(total) })}
      </span>
      {/* only the list size is live; the grid announces selection changes per row */}
      <span aria-live="polite" className="sr-only">
        {total === undefined ? '' : t('library.count', { count: total, formatted: fmt(total) })}
      </span>
      {durationMs !== null && (
        <span>{t('library.listDuration', { value: formatTotalDuration(durationMs, locale) })}</span>
      )}
      {selected > 1 && selectedMs !== null && (
        <span>{t('library.selectionDuration', { value: formatTotalDuration(selectedMs, locale) })}</span>
      )}
    </footer>
  );
}

function EmptyLibrary({ searching }: { searching: boolean }) {
  const { t } = useTranslation();
  const importFolder = useImportFolder();
  return (
    <div className="flex flex-col items-center gap-2 px-6 py-16 text-center">
      <Library aria-hidden="true" size={32} className="text-fg-muted" />
      <p className="font-semibold">{t(searching ? 'library.noResults' : 'library.emptyTitle')}</p>
      <p className="max-w-md text-fg-muted">{t(searching ? 'library.noResultsHint' : 'library.emptyHint')}</p>
      {!searching && (
        <Button
          onPress={() => void importFolder()}
          className="mt-2 flex min-h-8 items-center gap-2 rounded-md bg-accent px-4 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2"
        >
          <FolderInput aria-hidden="true" size={16} />
          {t('import.button')}
        </Button>
      )}
    </div>
  );
}

/** LIB-08: some files can't be found. Offers the two ways to fix it; not live (it isn't news). */
function MissingBanner({ count }: { count: number }) {
  const { t, i18n } = useTranslation();
  const files = useFileActions();
  const ready = useUi((s) => s.relocateReady);
  const locale = i18n.resolvedLanguage ?? 'en';
  const btn =
    'min-h-7 rounded-md border border-border-strong bg-surface px-2.5 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
  return (
    <div className="mx-3 mb-2 flex flex-wrap items-center gap-2 rounded-md border border-danger px-3 py-1.5">
      <AlertTriangle aria-hidden="true" size={14} className="shrink-0 text-danger" />
      <p className="flex-1">{t('missing.banner', { count, formatted: formatCount(count, locale) })}</p>
      {ready > 0 && (
        <Button className={btn} onPress={files.reviewRelocate}>
          {t('relocate.review', { count: ready, formatted: formatCount(ready, locale) })}
        </Button>
      )}
      <Button className={btn} onPress={files.relocate}>
        {t('missing.relocate')}
      </Button>
      <Button className={btn} onPress={files.openRemap}>
        {t('missing.remap')}
      </Button>
      <Button className={btn} onPress={files.checkMissing}>
        {t('missing.check')}
      </Button>
    </div>
  );
}

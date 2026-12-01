import { useQueryClient } from '@tanstack/react-query';
import { AlertTriangle, Bookmark, FolderInput, Library } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type TrackColumn, type TrackRow_Serialize as TrackRow } from '../../bindings';
import { Grid, type GridSort } from '../../components/grid/Grid';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { useFileActions } from '../files/api';
import { usePlayerActions } from '../player/api';
import { resolvedLayout, useColumnCatalog, visibleColumns } from './columns';
import { ColumnsMenu } from './components/ColumnsMenu';
import { useImportFolder } from './useImport';
import { useTrackWindow } from './useTrackWindow';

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
  const setSort = useUi((s) => s.setSort);
  const setStatus = useUi((s) => s.setStatus);
  const setDialog = useUi((s) => s.setDialog);
  const data = useTrackWindow(search, sort);
  const [selection, setSelection] = useState<Set<number>>(new Set());
  const [activeIndex, setActiveIndex] = useState<number | undefined>(undefined);
  const { refresh, getRow } = data;
  const player = usePlayerActions();

  useEffect(() => {
    if (refreshToken > 0) {
      refresh();
    }
  }, [refreshToken, refresh]);

  // New query → clear the selection (indexes refer to the old order).
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset on query change only
  useEffect(() => {
    setSelection(new Set());
    setActiveIndex(undefined);
  }, [search, sort]);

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

  const catalog = useColumnCatalog();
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
  const onSelectionChange = useCallback((next: Set<number>, index: number) => {
    setSelection(next);
    setActiveIndex(index);
  }, []);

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

  return (
    <section aria-labelledby="library-heading" className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-3 px-3 py-2">
        <h1 id="library-heading" className="font-semibold text-base">
          {t('nav.library')}
        </h1>
        <p className="text-fg-muted" aria-live="polite">
          {data.total === undefined
            ? t('app.loading')
            : t('library.count', { count: total, formatted: formatCount(total, locale) })}
        </p>
        <span className="flex-1" />
        <ColumnsMenu catalog={catalog} />
        <Button
          onPress={() => setDialog('saveView')}
          className="flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
        >
          <Bookmark aria-hidden="true" size={14} />
          {t('views.save')}
        </Button>
        {/* not live: the grid already announces selection changes per row */}
        {selection.size > 1 && (
          <p className="text-fg-muted">
            {t('library.selected', { count: selection.size, formatted: formatCount(selection.size, locale) })}
          </p>
        )}
      </header>
      {data.missing > 0 && <MissingBanner count={data.missing} />}
      {data.error && (
        <p role="alert" className="mx-3 mb-2 rounded-md border border-danger px-3 py-2 text-danger">
          {t(`errors.${data.error}`)}
        </p>
      )}
      <div className="min-h-0 flex-1 border-border border-t">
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
          onActiveChange={setActiveIndex}
          onActivate={onActivate}
          loadingLabel={t('app.loading')}
          resetKey={`${search}\u0000${JSON.stringify(sort)}`}
          empty={
            data.total === undefined ? (
              <p className="px-3 py-4 text-fg-muted">{t('app.loading')}</p>
            ) : (
              <EmptyLibrary searching={search.trim() !== ''} />
            )
          }
        />
      </div>
    </section>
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

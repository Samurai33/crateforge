import { AlertTriangle, FolderInput, Library, Star } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import type { TrackColumn, TrackRow_Serialize as TrackRow } from '../../bindings';
import { Grid, type GridColumn, type GridSort } from '../../components/grid/Grid';
import { ColorLabel } from '../../lib/colors';
import { formatBpm, formatCount, formatDate, formatDuration } from '../../lib/format';
import { useFileActions } from '../files/api';
import { usePlayerActions } from '../player/api';
import { TagChips } from '../tags/TagChips';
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

  const columns = useMemo<GridColumn<TrackRow>[]>(
    () => [
      {
        id: 'title',
        header: t('columns.title'),
        width: 280,
        sortable: true,
        cell: (r) =>
          r.missing ? (
            <span className="flex items-center gap-1">
              <AlertTriangle
                role="img"
                aria-label={t('library.missing')}
                size={12}
                className="shrink-0 text-danger"
              />
              {r.title}
            </span>
          ) : (
            r.title
          ),
      },
      { id: 'artist', header: t('columns.artist'), width: 200, sortable: true, cell: (r) => r.artist },
      {
        id: 'bpm',
        header: t('columns.bpm'),
        width: 72,
        align: 'end',
        sortable: true,
        cell: (r) => formatBpm(r.bpm, locale),
      },
      { id: 'key', header: t('columns.key'), width: 56, sortable: true, cell: (r) => r.key },
      {
        id: 'duration',
        header: t('columns.time'),
        width: 64,
        align: 'end',
        sortable: true,
        cell: (r) => formatDuration(r.durationMs),
      },
      { id: 'genre', header: t('columns.genre'), width: 140, sortable: true, cell: (r) => r.genre },
      { id: 'album', header: t('columns.album'), width: 180, sortable: true, cell: (r) => r.album },
      { id: 'label', header: t('columns.label'), width: 150, sortable: true, cell: (r) => r.label },
      { id: 'year', header: t('columns.year'), width: 60, align: 'end', sortable: true, cell: (r) => r.year },
      {
        id: 'rating',
        header: t('columns.rating'),
        width: 86,
        sortable: true,
        cell: (r) =>
          r.rating ? <Stars count={r.rating} label={t('rating.stars', { count: r.rating })} /> : '',
      },
      {
        id: 'tags',
        header: t('columns.tags'),
        width: 180,
        cell: (r) => (r.tags.length > 0 ? <TagChips tags={r.tags} /> : ''),
      },
      {
        id: 'color',
        header: t('columns.color'),
        width: 96,
        cell: (r) => (r.color ? <ColorLabel color={r.color} /> : ''),
      },
      {
        id: 'bitrate',
        header: t('columns.bitrate'),
        width: 76,
        align: 'end',
        sortable: true,
        cell: (r) => r.bitrate,
      },
      { id: 'format', header: t('columns.format'), width: 70, sortable: true, cell: (r) => r.format },
      {
        id: 'date_added',
        header: t('columns.added'),
        width: 120,
        sortable: true,
        cell: (r) => formatDate(r.dateAdded, locale),
      },
    ],
    [t, locale],
  );

  const onSortChange = useCallback(
    (s: GridSort) => {
      setSort({ column: s.columnId as TrackColumn, descending: s.descending });
      const col = columns.find((c) => c.id === s.columnId);
      const count = formatCount(data.total ?? 0, locale);
      setStatus(t(s.descending ? 'grid.sortedDesc' : 'grid.sortedAsc', { column: col?.header ?? '', count }));
    },
    [columns, data.total, locale, setSort, setStatus, t],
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
  const gridSort = sort ? { columnId: sort.column, descending: sort.descending } : undefined;

  return (
    <section aria-labelledby="library-heading" className="flex h-full min-h-0 flex-col">
      <header className="flex items-baseline gap-3 px-3 py-2">
        <h1 id="library-heading" className="font-semibold text-base">
          {t('nav.library')}
        </h1>
        <p className="text-fg-muted" aria-live="polite">
          {data.total === undefined
            ? t('app.loading')
            : t('library.count', { count: total, formatted: formatCount(total, locale) })}
        </p>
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
          selection={selection}
          onSelectionChange={onSelectionChange}
          onActiveChange={setActiveIndex}
          onActivate={onActivate}
          loadingLabel={t('app.loading')}
          resetKey={`${search}\u0000${sort?.column ?? ''}\u0000${String(sort?.descending ?? '')}`}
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

/** Filled stars for a rating; the text equivalent is for assistive tech (icons are hidden). */
function Stars({ count, label }: { count: number; label: string }) {
  return (
    <span className="inline-flex items-center">
      {Array.from({ length: count }, (_, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: fixed-length decorative icons
        <Star key={i} aria-hidden="true" size={11} className="fill-current" />
      ))}
      <span className="sr-only">{label}</span>
    </span>
  );
}

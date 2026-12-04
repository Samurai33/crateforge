import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Check,
  CircleCheck,
  ClipboardCopy,
  FileWarning,
  FileX,
  Library,
  Play,
  Scissors,
  Timer,
} from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useMemo, useState } from 'react';
import { Button, Checkbox, Label, Radio, RadioGroup } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { type BrokenRow_Serialize as BrokenRow, commands, events } from '../../bindings';
import { Grid, type GridColumn } from '../../components/grid/Grid';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { targetIds } from '../edit/shared';
import { sourceOf } from '../library/useTrackWindow';
import { announceBatch } from '../notifications/api';

const STATUSES = ['ok', 'corrupt', 'truncated', 'unreadable', 'timeout'] as const;
const DETAILS = [
  'open_failed',
  'unsupported',
  'budget_exceeded',
  'io_error',
  'decode_errors',
  'decoder_failed',
  'decoder_panic',
  'short_stream',
  'no_audio',
] as const;
const ICON: Record<string, ReactNode> = {
  ok: <CircleCheck aria-hidden="true" size={14} />,
  corrupt: <FileWarning aria-hidden="true" size={14} />,
  truncated: <Scissors aria-hidden="true" size={14} />,
  unreadable: <FileX aria-hidden="true" size={14} />,
  timeout: <Timer aria-hidden="true" size={14} />,
};
const REPORT_LIMIT = 1000;
export const BROKEN_KEY = ['broken'] as const;

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex size-4 shrink-0 items-center justify-center rounded border border-border-strong bg-bg group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus group-data-[selected]:bg-selection';
const dot =
  'flex size-4 shrink-0 items-center justify-center rounded-full border border-border-strong bg-bg group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus group-data-[selected]:border-selection';

/** CSV cell: quoted when needed, and a leading formula character defused. */
function esc(v: string | number): string {
  let s = String(v);
  if (typeof v === 'string' && /^[=+\-@\t\r]/.test(s)) {
    s = `'${s}`;
  }
  return /[",\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

/** Every track of the current list/search (not just the selection), by the same query the grid shows. */
async function currentListIds(): Promise<number[]> {
  const { listTotal, search, sort, listId } = useUi.getState();
  if (listTotal === 0) {
    return [];
  }
  const ids = await commands.libraryTrackIds(
    { offset: 0, limit: 1, sort, search: search.trim() === '' ? null : search, source: sourceOf(listId) },
    [[0, listTotal]],
  );
  return ids.filter((id): id is number => id !== null);
}

/** Find broken tracks (LIB-20): decode-scan the library and review corrupt / truncated files. */
export function BrokenView() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const fmt = useCallback((n: number) => formatCount(n, locale), [locale]);
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const selectionCount = useUi((s) => s.selection.length);
  const listTotal = useUi((s) => s.listTotal);
  const [scope, setScope] = useState<'selection' | 'list' | 'library'>('library');
  const [recheck, setRecheck] = useState(false);
  const [running, setRunning] = useState(false);
  const [marked, setMarked] = useState<Set<number>>(new Set());
  const report = useQuery({
    queryKey: BROKEN_KEY,
    queryFn: () => commands.brokenReport(REPORT_LIMIT),
  });

  // The scan runs as a job (progress is in the job tray): follow it to enable Start and refetch.
  useEffect(() => {
    let live = true;
    // Opening the page while a scan already runs: start in the running state.
    void commands.jobsList().then(
      (list) => {
        if (
          live &&
          list.some((j) => j.label === 'jobs.brokenScan' && (j.state === 'running' || j.state === 'queued'))
        ) {
          setRunning(true);
        }
      },
      () => undefined,
    );
    let unlisten: (() => void) | undefined;
    void events.jobUpdated
      .listen((e) => {
        if (e.payload.label !== 'jobs.brokenScan') {
          return;
        }
        const state = e.payload.state;
        setRunning(state === 'running' || state === 'queued');
        if (state === 'done') {
          void queryClient.invalidateQueries({ queryKey: BROKEN_KEY });
        }
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => {
      live = false;
      unlisten?.();
    };
  }, [queryClient]);

  const rows = report.data?.rows ?? [];
  const counts = new Map((report.data?.counts ?? []).map((c) => [c.status, c.count]));
  const bad = STATUSES.filter((s) => s !== 'ok').reduce((n, s) => n + (counts.get(s) ?? 0), 0);
  const scanned = counts.size > 0;

  // A new report: the marks pointed at the old rows.
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset whenever the report data changes
  useEffect(() => setMarked(new Set()), [report.data]);

  const start = async () => {
    try {
      let ids: number[] | null = null;
      if (scope === 'list') {
        ids = await currentListIds();
        if (ids.length === 0) {
          setStatus(t('broken.listEmpty'));
          return;
        }
      } else if (scope === 'selection') {
        ids = await targetIds(false);
        if (ids.length === 0) {
          setStatus(t('edit.noSelection'));
          return;
        }
      }
      setRunning(true);
      await commands.brokenScan(ids, recheck);
      setStatus(t('broken.started'));
    } catch (e) {
      setRunning(false);
      setError(t(`errors.${toApiError(e).code}`));
    }
  };

  const showInLibrary = () => {
    const ui = useUi.getState();
    ui.setView('library');
    ui.setSearch('is:broken');
  };

  const marks = [...marked].flatMap((i) => {
    const id = rows[i]?.id;
    return id === null || id === undefined ? [] : [id];
  });
  const archive = () => {
    commands.tracksArchive(marks, true).then(
      (n) => {
        void announceBatch(t('dupes.archived', { count: n, formatted: fmt(n) }));
        void queryClient.invalidateQueries();
      },
      (e: unknown) => setError(t(`errors.${toApiError(e).code}`)),
    );
  };

  const detailText = useCallback(
    (detail: string | null) =>
      detail === null ? '' : t(`broken.detail.${detail}`, { defaultValue: detail }),
    [t],
  );

  const copyReport = () => {
    const header = ['title', 'artist', 'status', 'detail'].map((k) => t(`broken.csv.${k}`));
    const lines = rows.map((r) =>
      [
        r.title ?? '',
        r.artist ?? '',
        t(`broken.status.${r.status}`, { defaultValue: r.status }),
        detailText(r.detail),
      ]
        .map(esc)
        .join(','),
    );
    const text = [header.map(esc).join(','), ...lines].join('\r\n');
    navigator.clipboard.writeText(text).then(
      () => setStatus(t('broken.csv.copied', { count: rows.length, formatted: fmt(rows.length) })),
      () => setError(t('broken.csv.failed')),
    );
  };

  const getRow = useCallback((i: number) => rows[i], [rows]);
  const columns = useMemo<GridColumn<BrokenRow>[]>(
    () => [
      {
        id: 'title',
        header: t('columns.title'),
        width: 280,
        cell: (r) => <span className="truncate">{r.title ?? ''}</span>,
      },
      {
        id: 'artist',
        header: t('columns.artist'),
        width: 200,
        cell: (r) => <span className="truncate">{r.artist ?? ''}</span>,
      },
      {
        id: 'status',
        header: t('broken.col.status'),
        width: 140,
        cell: (r) => (
          <span className="flex items-center gap-1.5">
            {ICON[r.status]}
            {t(`broken.status.${r.status}`, { defaultValue: r.status })}
          </span>
        ),
      },
      {
        id: 'detail',
        header: t('broken.col.detail'),
        width: 320,
        cell: (r) => <span className="truncate">{detailText(r.detail)}</span>,
      },
    ],
    [t, detailText],
  );
  const noop = useCallback(() => undefined, []);

  return (
    <section aria-labelledby="broken-title" className="flex h-full min-h-0 flex-col gap-3 overflow-auto p-4">
      <div>
        <h1 id="broken-title" className="font-semibold text-base">
          {t('broken.title')}
        </h1>
        <p className="text-fg-muted">{t('broken.intro')}</p>
      </div>
      <div className="flex flex-wrap items-start gap-x-6 gap-y-3">
        <RadioGroup
          value={scope}
          onChange={(v) => setScope(v === 'selection' || v === 'list' ? v : 'library')}
          className="flex flex-col gap-1.5"
        >
          <Label className="font-semibold">{t('broken.scope')}</Label>
          <Radio value="library" className="group flex items-center gap-2">
            <span className={dot}>
              <span className="invisible size-2 rounded-full bg-selection group-data-[selected]:visible" />
            </span>
            {t('broken.scopeLibrary')}
          </Radio>
          <Radio
            value="list"
            isDisabled={listTotal === 0}
            className="group flex items-center gap-2 data-[disabled]:opacity-50"
          >
            <span className={dot}>
              <span className="invisible size-2 rounded-full bg-selection group-data-[selected]:visible" />
            </span>
            {t('broken.scopeList', { count: listTotal, formatted: fmt(listTotal) })}
          </Radio>
          <Radio
            value="selection"
            isDisabled={selectionCount === 0}
            className="group flex items-center gap-2 data-[disabled]:opacity-50"
          >
            <span className={dot}>
              <span className="invisible size-2 rounded-full bg-selection group-data-[selected]:visible" />
            </span>
            {t('broken.scopeSelection', { count: selectionCount, formatted: fmt(selectionCount) })}
          </Radio>
        </RadioGroup>
        <Checkbox isSelected={recheck} onChange={setRecheck} className="group mt-6 flex items-center gap-2">
          <span className={box}>
            <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
          </span>
          {t('broken.recheck')}
        </Checkbox>
        <Button className={`${primary} mt-5`} isDisabled={running} onPress={() => void start()}>
          <Play aria-hidden="true" size={14} />
          {running ? t('broken.running') : t('broken.start')}
        </Button>
      </div>

      {scanned && (
        <ul aria-label={t('broken.counts')} className="flex flex-wrap gap-2">
          {STATUSES.filter((s) => counts.has(s)).map((s) => (
            <li key={s} className="flex items-center gap-1.5 rounded-md border border-border px-2.5 py-1">
              {ICON[s]}
              <span>{t(`broken.status.${s}`)}</span>
              <span className="font-semibold tabular-nums">{fmt(counts.get(s) ?? 0)}</span>
            </li>
          ))}
        </ul>
      )}

      <details className="text-fg-muted text-xs">
        <summary className="cursor-default font-semibold text-fg">{t('broken.detailsHelp')}</summary>
        <dl className="mt-1 grid grid-cols-[max-content_1fr] gap-x-3 gap-y-0.5">
          {DETAILS.map((d) => (
            <div key={d} className="contents">
              <dt className="font-semibold">{t(`broken.detail.${d}`)}</dt>
              <dd>{t(`broken.explain.${d}`)}</dd>
            </div>
          ))}
        </dl>
      </details>

      {scanned && (
        <div className="flex flex-wrap items-center gap-2">
          <Button className={btn} isDisabled={bad === 0} onPress={showInLibrary}>
            <Library aria-hidden="true" size={14} />
            {t('broken.show')}
          </Button>
          <Button className={btn} isDisabled={marks.length === 0} onPress={archive}>
            {t('broken.archive', { count: marks.length, formatted: fmt(marks.length) })}
          </Button>
          <Button className={btn} isDisabled={rows.length === 0} onPress={copyReport}>
            <ClipboardCopy aria-hidden="true" size={14} />
            {t('broken.csv.copy')}
          </Button>
          <p role="status" className="min-w-0 flex-1 text-fg-muted text-xs">
            {bad > REPORT_LIMIT
              ? t('broken.capped', { shown: fmt(rows.length), total: fmt(bad) })
              : t('broken.showing', { count: rows.length, formatted: fmt(rows.length) })}
          </p>
        </div>
      )}

      <div className="min-h-64 flex-1 border-border border-t">
        <Grid
          label={t('broken.gridLabel')}
          rowCount={rows.length}
          columns={columns}
          getRow={getRow}
          onRangeChange={noop}
          selectionMode="toggle"
          selection={marked}
          onSelectionChange={setMarked}
          loadingLabel={t('app.loading')}
          empty={
            <p className="px-3 py-4 text-fg-muted">
              {report.isError
                ? t('broken.loadFailed')
                : scanned
                  ? t('broken.none')
                  : t('broken.neverScanned')}
            </p>
          }
        />
      </div>
    </section>
  );
}

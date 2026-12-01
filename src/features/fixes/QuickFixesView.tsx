import { useQuery } from '@tanstack/react-query';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Check, RefreshCw, RotateCcw, Wand2 } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Button, Checkbox, ListBox, ListBoxItem, type Selection } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type FixId, type FixPreviewRow } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount, formatDate } from '../../lib/format';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[indeterminate]:bg-accent group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';
const ROW_HEIGHT = 56;
/** Visual separator between old and new (screen readers hear "becomes"). */
const ARROW = ' → ';

/** The fixes' counts (from the last scan) and a way to start a scan. */
export function useFixCounts() {
  return useQuery({ queryKey: ['fixes', 'counts'], queryFn: () => commands.fixesCounts() });
}

/** Starts a scan unless one ran this session. */
export function useEnsureScan() {
  const counts = useFixCounts();
  const started = useRef(false);
  useEffect(() => {
    if (counts.data && counts.data.scannedAt === null && !started.current) {
      started.current = true;
      commands.fixesScan().catch(() => {
        started.current = false;
      });
    }
  }, [counts.data]);
  return counts;
}

/**
 * Quick Fixes (FIX-01/02/07): each fix with how many tracks it would change; pick one to preview
 * old → new per field, tick tracks, apply (one undoable action, backed up first) or ignore.
 */
export function QuickFixesView() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const counts = useEnsureScan();
  const [fix, setFix] = useState<FixId | null>(null);
  const scan = counts.data;
  const list = useMemo(() => {
    const all = scan?.counts ?? [];
    // Fixes with work first (largest first), the rest after in their usual order.
    return [...all].sort(
      (a, b) => Number(b.count > 0) - Number(a.count > 0) || (b.count > 0 ? b.count - a.count : 0),
    );
  }, [scan]);
  const total = list.reduce((n, c) => n + c.count, 0);
  const selected = fix ?? list.find((c) => c.count > 0)?.fix ?? null;

  return (
    <section aria-labelledby="fixes-heading" className="flex h-full min-h-0 flex-col">
      <header className="flex flex-wrap items-center gap-3 px-3 py-2">
        <h1 id="fixes-heading" className="font-semibold text-base">
          {t('nav.quickFixes')}
        </h1>
        <p className="text-fg-muted" aria-live="polite">
          {scan?.scannedAt == null
            ? t('fixes.scanning')
            : t('fixes.summary', {
                count: total,
                formatted: formatCount(total, locale),
                when: formatDate(scan.scannedAt, locale),
              })}
        </p>
        <span className="flex-1" />
        <Button onPress={() => void commands.fixesScan()} className={btn}>
          <RefreshCw aria-hidden="true" size={14} />
          {t('fixes.rescan')}
        </Button>
      </header>
      <div className="flex min-h-0 flex-1 border-border border-t">
        <ListBox
          aria-label={t('fixes.listLabel')}
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={selected ? [selected] : []}
          onSelectionChange={(keys: Selection) => {
            const [key] = keys === 'all' ? [] : [...keys];
            if (typeof key === 'string') {
              setFix(key as FixId);
            }
          }}
          className="flex w-80 shrink-0 flex-col gap-0.5 overflow-auto border-border border-r p-2 outline-none"
        >
          {list.map((c) => (
            <ListBoxItem
              key={c.fix}
              id={c.fix}
              textValue={t(`fixes.names.${c.fix}`)}
              className="flex cursor-default flex-col gap-0.5 rounded-md px-2 py-1.5 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[hovered]:bg-surface-raised data-[selected]:bg-selection data-[selected]:text-selection-fg"
            >
              <span className="flex items-center gap-2">
                <Wand2 aria-hidden="true" size={14} className="shrink-0" />
                <span className="min-w-0 flex-1 truncate font-semibold">{t(`fixes.names.${c.fix}`)}</span>
                <span className="shrink-0 tabular-nums">
                  {c.count > 0 ? formatCount(c.count, locale) : t('fixes.none')}
                </span>
              </span>
            </ListBoxItem>
          ))}
        </ListBox>
        <div className="min-w-0 flex-1">
          {selected ? (
            <FixPreviewPane key={selected} fix={selected} />
          ) : (
            <p className="p-6 text-fg-muted">
              {scan?.scannedAt == null ? t('fixes.scanning') : t('fixes.allClean')}
            </p>
          )}
        </div>
      </div>
    </section>
  );
}

function FixPreviewPane({ fix }: { fix: FixId }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const preview = useQuery({
    queryKey: ['fixes', 'preview', fix],
    queryFn: () => commands.fixesPreview(fix),
  });
  const rows = preview.data?.rows ?? [];
  const total = preview.data?.total ?? 0;
  const [ticked, setTicked] = useState<Set<number>>(new Set());
  // New preview → everything ticked (the common case is "apply all").
  useEffect(() => {
    setTicked(new Set((preview.data?.rows ?? []).map((r) => r.trackId ?? 0)));
  }, [preview.data]);
  const allTicked = rows.length > 0 && ticked.size === rows.length;
  const report = (e: unknown) => setError(t(`errors.${toApiError(e).code}`));

  const apply = (ids: number[] | null) => {
    commands.fixesApply(fix, ids ?? [], ids === null).then(() => setStatus(t('fixes.applying')), report);
  };
  const ignore = () => {
    const ids = [...ticked];
    commands.fixesIgnore(fix, ids, true).then(() => {
      setStatus(t('fixes.ignored', { count: ids.length, formatted: formatCount(ids.length, locale) }));
      void preview.refetch();
      void commands.fixesScan();
    }, report);
  };
  const reset = () => {
    commands.fixesResetIgnores(fix).then((n) => {
      setStatus(t('fixes.restored', { count: n, formatted: formatCount(n, locale) }));
      void preview.refetch();
      void commands.fixesScan();
    }, report);
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-col gap-2 px-4 py-3">
        <h2 className="font-semibold text-base">{t(`fixes.names.${fix}`)}</h2>
        <p className="text-fg-muted">{t(`fixes.descriptions.${fix}`)}</p>
        <div role="status" className="min-h-5">
          {preview.isLoading
            ? t('app.loading')
            : t('fixes.previewSummary', {
                count: total,
                formatted: formatCount(total, locale),
                shown: formatCount(rows.length, locale),
              })}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Checkbox
            isSelected={allTicked}
            isIndeterminate={ticked.size > 0 && !allTicked}
            onChange={(on) => setTicked(on ? new Set(rows.map((r) => r.trackId ?? 0)) : new Set())}
            isDisabled={rows.length === 0}
            className="group flex items-center gap-2"
          >
            <span className={box}>
              <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
            </span>
            {t('fixes.tickAll')}
          </Checkbox>
          <span className="flex-1" />
          <Button onPress={reset} className={btn}>
            <RotateCcw aria-hidden="true" size={14} />
            {t('fixes.resetIgnored')}
          </Button>
          <Button onPress={ignore} isDisabled={ticked.size === 0} className={btn}>
            {t('fixes.ignore', { count: ticked.size, formatted: formatCount(ticked.size, locale) })}
          </Button>
          {total > rows.length ? (
            <Button onPress={() => apply(null)} isDisabled={total === 0} className={primary}>
              {t('fixes.applyAll', { count: total, formatted: formatCount(total, locale) })}
            </Button>
          ) : (
            <Button onPress={() => apply([...ticked])} isDisabled={ticked.size === 0} className={primary}>
              {t('fixes.apply', { count: ticked.size, formatted: formatCount(ticked.size, locale) })}
            </Button>
          )}
        </div>
      </div>
      <PreviewRows rows={rows} ticked={ticked} setTicked={setTicked} />
    </div>
  );
}

/** Virtualized list of tracks with their changes; a checkbox per track. */
function PreviewRows({
  rows,
  ticked,
  setTicked,
}: {
  rows: FixPreviewRow[];
  ticked: Set<number>;
  setTicked: (s: Set<number>) => void;
}) {
  const { t } = useTranslation();
  const scrollRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ROW_HEIGHT,
    overscan: 6,
  });
  const none = t('inspector.none');
  return (
    <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto border-border border-t">
      <ul
        aria-label={t('fixes.previewLabel')}
        className="relative m-0 list-none p-0"
        style={{ height: virtualizer.getTotalSize() }}
      >
        {virtualizer.getVirtualItems().map((item) => {
          const row = rows[item.index];
          if (!row) {
            return null;
          }
          const id = row.trackId ?? 0;
          return (
            <li
              key={item.key}
              aria-setsize={rows.length}
              aria-posinset={item.index + 1}
              className="absolute left-0 flex w-full items-start gap-3 border-border/50 border-b px-4 py-1.5"
              style={{ transform: `translateY(${item.start}px)`, height: ROW_HEIGHT }}
            >
              <Checkbox
                aria-label={t('fixes.tickTrack', { title: row.title ?? none })}
                isSelected={ticked.has(id)}
                onChange={(on) => {
                  const next = new Set(ticked);
                  if (on) {
                    next.add(id);
                  } else {
                    next.delete(id);
                  }
                  setTicked(next);
                }}
                className="group mt-0.5 flex items-center"
              >
                <span className={box}>
                  <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
                </span>
              </Checkbox>
              <div className="flex min-w-0 flex-1 flex-col">
                <span className="truncate text-fg-muted text-xs">
                  {t('fixes.trackLine', { title: row.title ?? none, artist: row.artist ?? none })}
                </span>
                {row.changes.map((c) => (
                  <span key={c.field} className="truncate">
                    <span className="text-fg-muted">
                      {t('fixes.fieldPrefix', { field: t(`fixes.fields.${c.field}`) })}
                    </span>
                    <del className="text-fg-muted">{c.old ?? none}</del>
                    <span aria-hidden="true">{ARROW}</span>
                    <span className="sr-only">{t('fixes.becomes')}</span>
                    <ins className="font-semibold no-underline">{c.new ?? none}</ins>
                  </span>
                ))}
              </div>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

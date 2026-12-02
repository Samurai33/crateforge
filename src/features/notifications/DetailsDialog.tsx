import { useQueryClient } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Button, Dialog, Heading, Modal, ModalOverlay } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { commands, type DetailEntry_Serialize as DetailEntry } from '../../bindings';
import { Grid, type GridColumn } from '../../components/grid/Grid';
import { formatCount, formatDateTime, formatDuration } from '../../lib/format';
import { HISTORY_KEY } from './api';
import { batchLabel, fieldLabel } from './labels';
import { useNotifications } from './store';

const PAGE = 200;
const NONE = new Set<number>();
const noop = () => undefined;

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';

/** A stored value (JSON text) as display text: empty → "empty", strings unquoted, numbers localized. */
export function displayValue(t: TFunction, locale: string, field: string, json: string): string {
  let value: unknown;
  try {
    value = JSON.parse(json);
  } catch {
    return json;
  }
  if (value === null || value === undefined || value === '') {
    return t('notifications.empty');
  }
  if (typeof value === 'number') {
    if (field === 'date_added' || field === 'date_archived') {
      return formatDateTime(value, locale);
    }
    if (field === 'duration_ms') {
      return formatDuration(value);
    }
    return new Intl.NumberFormat(locale, { maximumFractionDigits: 2 }).format(value);
  }
  if (typeof value === 'string') {
    return value;
  }
  return JSON.stringify(value);
}

/** Per-entity summary of the changes that are not track fields ("12 playlist entries"). */
function otherSummary(t: TFunction, locale: string, entity: string, count: number): string {
  return t(`notifications.other.${entity}`, {
    count,
    formatted: formatCount(count, locale),
    defaultValue: t('notifications.other.unknown', { count, formatted: formatCount(count, locale), entity }),
  });
}

/** What one undo batch changed, paged (LIB-25): track · field · old → new, from `edit_log`. */
export function DetailsDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const details = useNotifications((s) => s.details);
  const close = useNotifications((s) => s.closeDetails);
  return (
    <ModalOverlay
      isOpen={details !== null}
      onOpenChange={(o) => !o && close()}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="flex max-h-full w-full max-w-4xl flex-col overflow-hidden rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex min-h-0 flex-col gap-3 p-4 outline-none">
          {details && (
            <DetailsBody id={details.id} label={details.label} locale={locale} t={t} close={close} />
          )}
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function DetailsBody({
  id,
  label,
  locale,
  t,
  close,
}: {
  id: number;
  label: string;
  locale: string;
  t: TFunction;
  close: () => void;
}) {
  const [failed, setFailed] = useState(false);
  const [total, setTotal] = useState<number | null>(null);
  const [other, setOther] = useState<{ entity: string; count: number }[]>([]);
  const [, setVersion] = useState(0);
  const pages = useRef(new Map<number, DetailEntry[]>());
  const inflight = useRef(new Set<number>());
  const queryClient = useQueryClient();

  // Pages of 200 are fetched as the grid scrolls (like the track window); the batch is immutable.
  const load = useCallback(
    async (page: number) => {
      if (pages.current.has(page) || inflight.current.has(page)) {
        return;
      }
      inflight.current.add(page);
      try {
        const result = await queryClient.fetchQuery({
          queryKey: [...HISTORY_KEY, 'details', id, page],
          queryFn: () => commands.historyDetails(id, page * PAGE, PAGE),
        });
        pages.current.set(page, result.entries);
        setTotal(result.total);
        if (page === 0) {
          setOther(result.other);
        }
        setVersion((v) => v + 1);
      } catch {
        setFailed(true);
      } finally {
        inflight.current.delete(page);
      }
    },
    [id, queryClient],
  );
  useEffect(() => {
    void load(0);
  }, [load]);
  const getRow = useCallback((i: number): DetailEntry | undefined => {
    return pages.current.get(Math.floor(i / PAGE))?.[i % PAGE];
  }, []);
  const onRangeChange = useCallback(
    (start: number, end: number) => {
      for (let p = Math.floor(start / PAGE); p <= Math.floor(end / PAGE); p++) {
        void load(p);
      }
    },
    [load],
  );
  const loaded = total !== null;
  const rowCount = total ?? 0;
  const columns = useMemo<GridColumn<DetailEntry>[]>(
    () => [
      {
        id: 'track',
        header: t('notifications.col.track'),
        width: 300,
        cell: (r) => (
          <span className="truncate">
            {r.artist
              ? t('notifications.trackArtist', {
                  title: r.title ?? t('notifications.untitled'),
                  artist: r.artist,
                })
              : (r.title ?? t('notifications.untitled'))}
          </span>
        ),
      },
      { id: 'field', header: t('notifications.col.field'), width: 130, cell: (r) => fieldLabel(t, r.field) },
      {
        id: 'old',
        header: t('notifications.col.old'),
        width: 220,
        cell: (r) => <span className="truncate">{displayValue(t, locale, r.field, r.old)}</span>,
      },
      {
        id: 'new',
        header: t('notifications.col.new'),
        width: 220,
        cell: (r) => <span className="truncate">{displayValue(t, locale, r.field, r.new)}</span>,
      },
    ],
    [t, locale],
  );
  const fmt = (n: number) => formatCount(n, locale);

  return (
    <>
      <Heading slot="title" className="font-semibold text-base">
        {t('notifications.detailsTitle', { action: batchLabel(t, label) })}
      </Heading>
      <p role="status" className="text-fg-muted">
        {loaded
          ? t('notifications.detailsTotal', { count: rowCount, formatted: fmt(rowCount) })
          : t('app.loading')}
      </p>
      {failed && <p className="text-danger">{t('notifications.detailsFailed')}</p>}
      {other.length > 0 && (
        <ul className="flex flex-col gap-0.5">
          {other.map((o) => (
            <li key={o.entity}>{otherSummary(t, locale, o.entity, o.count)}</li>
          ))}
        </ul>
      )}
      <div className="h-[45vh] min-h-48 border-border border-y">
        <Grid
          label={t('notifications.detailsGrid')}
          rowCount={rowCount}
          columns={columns}
          getRow={getRow}
          onRangeChange={onRangeChange}
          selectionMode="toggle"
          selection={NONE}
          onSelectionChange={noop}
          loadingLabel={t('app.loading')}
          empty={
            <p className="px-3 py-4 text-fg-muted">
              {loaded ? t('notifications.detailsNoFields') : t('app.loading')}
            </p>
          }
        />
      </div>
      <div className="flex justify-end gap-2">
        <Button autoFocus onPress={close} className={btn}>
          {t('common.close')}
        </Button>
      </div>
    </>
  );
}

import { useInfiniteQuery } from '@tanstack/react-query';
import type { TFunction } from 'i18next';
import { useCallback, useMemo, useState } from 'react';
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
  const query = useInfiniteQuery({
    queryKey: [...HISTORY_KEY, 'details', id],
    initialPageParam: 0,
    queryFn: async ({ pageParam }) => {
      try {
        return await commands.historyDetails(id, pageParam, PAGE);
      } catch (e) {
        setFailed(true);
        throw e;
      }
    },
    getNextPageParam: (last, pages) => {
      const loaded = pages.reduce((n, p) => n + p.entries.length, 0);
      return last.entries.length > 0 && loaded < last.total ? loaded : undefined;
    },
  });
  const rows = useMemo(() => (query.data?.pages ?? []).flatMap((p) => p.entries), [query.data]);
  const total = query.data?.pages[0]?.total ?? 0;
  const other = query.data?.pages[0]?.other ?? [];
  const getRow = useCallback((i: number): DetailEntry | undefined => rows[i], [rows]);
  const columns = useMemo<GridColumn<DetailEntry>[]>(
    () => [
      {
        id: 'track',
        header: t('notifications.col.track'),
        width: 300,
        cell: (r) => (
          <span className="truncate">
            {r.title ?? t('notifications.untitled')}
            {r.artist ? ` — ${r.artist}` : ''}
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
        {query.isPending
          ? t('app.loading')
          : t('notifications.detailsShowing', { shown: fmt(rows.length), total: fmt(total) })}
      </p>
      {(query.isError || failed) && <p className="text-danger">{t('notifications.detailsFailed')}</p>}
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
          rowCount={rows.length}
          columns={columns}
          getRow={getRow}
          onRangeChange={noop}
          selectionMode="toggle"
          selection={NONE}
          onSelectionChange={noop}
          loadingLabel={t('app.loading')}
          empty={
            <p className="px-3 py-4 text-fg-muted">
              {query.isPending ? t('app.loading') : t('notifications.detailsNoFields')}
            </p>
          }
        />
      </div>
      <div className="flex justify-end gap-2">
        {query.hasNextPage && (
          <Button
            className={btn}
            isDisabled={query.isFetchingNextPage}
            onPress={() => void query.fetchNextPage()}
          >
            {t('notifications.loadMore')}
          </Button>
        )}
        <Button autoFocus onPress={close} className={btn}>
          {t('common.close')}
        </Button>
      </div>
    </>
  );
}

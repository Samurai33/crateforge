import { useQuery, useQueryClient } from '@tanstack/react-query';
import { AlertTriangle, BellOff, CheckCircle2, Clock, Lightbulb, X } from 'lucide-react';
import { type ReactNode, useRef } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, type HealthItem, type LibraryHealth_Serialize as LibraryHealth } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { useFileActions } from '../files/api';
import { OutsideRootsNotice } from '../files/components/OutsideRootsNotice';
import { useFixCounts } from '../fixes/QuickFixesView';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const ghost =
  'flex min-h-6 min-w-6 items-center justify-center gap-1 rounded-md px-1.5 text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';

const DAY_MS = 24 * 60 * 60 * 1000;
/** A backup older than this (or none) is "overdue". */
const BACKUP_OVERDUE_MS = 7 * DAY_MS;
/** More distinct genres than this suggests a cleanup (Lexicon uses the same order of magnitude). */
const TOO_MANY_GENRES = 40;

export function useHealth() {
  return useQuery({ queryKey: ['health'], queryFn: () => commands.healthGet() });
}

interface Entry {
  item: HealthItem;
  urgent: boolean;
  text: string;
  actions: { label: string; run: () => void }[];
}

/** "Days ago" with Intl (UX.md §4: formatted per locale). */
function backupAge(ms: number | null, now: number, locale: string, never: string): string {
  if (ms === null) {
    return never;
  }
  const days = Math.floor((now - ms) / DAY_MS);
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' });
  if (days >= 1) {
    return rtf.format(-days, 'day');
  }
  return rtf.format(-Math.max(0, Math.floor((now - ms) / 3_600_000)), 'hour');
}

/**
 * Library health home (LIB-15): a few counts, then "fix now" items (missing files, overdue backup)
 * and suggestions, each with a fix action, snooze (a week) and dismiss.
 */
export function HealthView() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const health = useHealth();
  const fixes = useFixCounts();
  const queryClient = useQueryClient();
  const files = useFileActions();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  const h = health.data;
  const fixTotal = (fixes.data?.counts ?? []).reduce((n, c) => n + c.count, 0);
  const now = Date.now();

  const refresh = () => void queryClient.invalidateQueries({ queryKey: ['health'] });
  // Actions here usually remove the row (or button) that had focus: move focus to the page
  // heading instead of letting it fall to <body> (2.4.3). Two frames: after the row is gone.
  const headingRef = useRef<HTMLHeadingElement>(null);
  const refocus = () => requestAnimationFrame(() => requestAnimationFrame(() => headingRef.current?.focus()));
  const run = async (f: () => Promise<unknown>, done?: string) => {
    try {
      await f();
      if (done) {
        setStatus(done);
      }
    } catch (e) {
      setError(t(`errors.${toApiError(e).code}`));
    } finally {
      refresh();
      refocus();
    }
  };
  const showTracks = (search: string) => {
    const ui = useUi.getState();
    ui.setList(null);
    ui.setSearch(search);
  };
  const fmt = (n: number) => formatCount(n, locale);

  const entries: Entry[] = h ? buildEntries(h, fixTotal, now) : [];
  function buildEntries(h: LibraryHealth, fixTotal: number, now: number): Entry[] {
    const list: Entry[] = [];
    const show = (search: string) => ({ label: t('health.showTracks'), run: () => showTracks(search) });
    if (h.missing > 0) {
      list.push({
        item: 'missingFiles',
        urgent: true,
        text: t('health.items.missingFiles', { count: h.missing, formatted: fmt(h.missing) }),
        actions: [show('is:missing'), { label: t('health.relocate'), run: files.relocate }],
      });
    }
    if (h.tracks > 0 && (h.lastBackup === null || now - h.lastBackup > BACKUP_OVERDUE_MS)) {
      list.push({
        item: 'backupOverdue',
        urgent: true,
        text:
          h.lastBackup === null
            ? t('health.items.backupNever')
            : t('health.items.backupOverdue', { age: backupAge(h.lastBackup, now, locale, '') }),
        actions: [
          {
            label: t('health.backupNow'),
            run: () => void run(() => commands.healthBackupNow(), t('health.backupDone')),
          },
        ],
      });
    }
    if (fixTotal > 0) {
      list.push({
        item: 'quickFixes',
        urgent: false,
        text: t('health.items.quickFixes', { count: fixTotal, formatted: fmt(fixTotal) }),
        actions: [{ label: t('health.openQuickFixes'), run: () => useUi.getState().setView('quickFixes') }],
      });
    }
    if (h.unanalyzed > 0) {
      list.push({
        item: 'unanalyzed',
        urgent: false,
        text: t('health.items.unanalyzed', { count: h.unanalyzed, formatted: fmt(h.unanalyzed) }),
        actions: [show('no:analyzed')],
      });
    }
    if (h.noCues > 0) {
      list.push({
        item: 'noCues',
        urgent: false,
        text: t('health.items.noCues', { count: h.noCues, formatted: fmt(h.noCues) }),
        actions: [show('no:cues')],
      });
    }
    if (h.emptyPlaylists > 0) {
      list.push({
        item: 'emptyPlaylists',
        urgent: false,
        text: t('health.items.emptyPlaylists', { count: h.emptyPlaylists, formatted: fmt(h.emptyPlaylists) }),
        actions: [
          {
            label: t('health.deleteEmpty'),
            run: () =>
              void run(async () => {
                const n = await commands.healthDeleteEmptyPlaylists();
                setStatus(t('health.deletedEmpty', { count: n, formatted: fmt(n) }));
                useUi.getState().bumpLibrary();
                await queryClient.invalidateQueries({ queryKey: ['lists'] });
              }),
          },
        ],
      });
    }
    if (h.genres > TOO_MANY_GENRES) {
      list.push({
        item: 'tooManyGenres',
        urgent: false,
        text: t('health.items.tooManyGenres', { count: h.genres, formatted: fmt(h.genres) }),
        actions: [{ label: t('health.cleanGenres'), run: () => useUi.getState().setView('genres') }],
      });
    }
    return list.filter((e) => !h.hidden.includes(e.item));
  }

  const hide = (item: HealthItem, dismiss: boolean) =>
    void run(() => commands.healthHide(item, dismiss), t(dismiss ? 'health.dismissed' : 'health.snoozed'));
  const urgent = entries.filter((e) => e.urgent);
  const suggestions = entries.filter((e) => !e.urgent);
  const backupOld = h ? h.lastBackup === null || now - h.lastBackup > BACKUP_OVERDUE_MS : false;

  return (
    <section aria-labelledby="health-heading" className="h-full overflow-auto">
      <div className="mx-auto flex max-w-3xl flex-col gap-6 p-6">
        <h1
          id="health-heading"
          ref={headingRef}
          tabIndex={-1}
          className="font-semibold text-lg outline-none focus-visible:outline-2 focus-visible:outline-focus"
        >
          {t('health.title')}
        </h1>
        {health.isError && <p className="text-danger">{t('health.loadFailed')}</p>}
        {h && (
          <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4">
            <Stat label={t('health.stats.tracks')} value={fmt(h.tracks)} />
            <Stat label={t('health.stats.addedWeek')} value={fmt(h.addedWeek)} />
            <Stat label={t('health.stats.genres')} value={fmt(h.genres)} />
            <Stat
              label={t('health.stats.lastBackup')}
              value={backupAge(h.lastBackup, now, locale, t('health.never'))}
              warn={h.tracks > 0 && backupOld}
            />
          </dl>
        )}
        {h && h.tracks === 0 && <p className="text-fg-muted">{t('health.empty')}</p>}
        {h && h.tracks > 0 && entries.length === 0 && (
          <p className="flex items-center gap-2">
            <CheckCircle2 aria-hidden="true" size={16} className="text-accent" />
            {t('health.allGood')}
          </p>
        )}
        <OutsideRootsNotice />
        {urgent.length > 0 && (
          <Group
            title={t('health.fixNow')}
            icon={<AlertTriangle aria-hidden="true" size={16} className="text-danger" />}
          >
            {urgent.map((e) => (
              <Row key={e.item} entry={e} onHide={hide} />
            ))}
          </Group>
        )}
        {suggestions.length > 0 && (
          <Group
            title={t('health.suggestions')}
            icon={<Lightbulb aria-hidden="true" size={16} className="text-accent" />}
          >
            {suggestions.map((e) => (
              <Row key={e.item} entry={e} onHide={hide} />
            ))}
          </Group>
        )}
        {h && h.hidden.length > 0 && (
          <div>
            <Button
              className={btn}
              onPress={() => void run(() => commands.healthReset(), t('health.resetDone'))}
            >
              {t('health.showHidden', { count: h.hidden.length, formatted: fmt(h.hidden.length) })}
            </Button>
          </div>
        )}
      </div>
    </section>
  );
}

function Stat({ label, value, warn = false }: { label: string; value: string; warn?: boolean }) {
  const { t } = useTranslation();
  return (
    <div className="rounded-md border border-border bg-surface p-3">
      <dt className="text-fg-muted text-xs">{label}</dt>
      <dd
        className={`flex items-center gap-1.5 font-semibold text-base tabular-nums ${warn ? 'text-danger' : ''}`}
      >
        {warn && (
          <>
            <Clock aria-hidden="true" size={14} />
            <span className="sr-only">{t('health.overdue')}</span>
          </>
        )}
        {value}
      </dd>
    </div>
  );
}

function Group({ title, icon, children }: { title: string; icon: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="flex items-center gap-2 font-semibold">
        {icon}
        {title}
      </h2>
      <ul className="flex flex-col gap-2">{children}</ul>
    </section>
  );
}

function Row({ entry, onHide }: { entry: Entry; onHide: (item: HealthItem, dismiss: boolean) => void }) {
  const { t } = useTranslation();
  return (
    <li className="flex flex-wrap items-center gap-2 rounded-md border border-border bg-surface px-3 py-2">
      <p className="min-w-0 flex-1">{entry.text}</p>
      {entry.actions.map((a) => (
        <Button key={a.label} className={btn} onPress={a.run}>
          {a.label}
        </Button>
      ))}
      <Button
        className={ghost}
        aria-label={t('health.snoozeLabel', { item: entry.text })}
        onPress={() => onHide(entry.item, false)}
      >
        <BellOff aria-hidden="true" size={14} />
        <span className="text-xs">{t('health.snooze')}</span>
      </Button>
      <Button
        className={ghost}
        aria-label={t('health.dismissLabel', { item: entry.text })}
        onPress={() => onHide(entry.item, true)}
      >
        <X aria-hidden="true" size={14} />
      </Button>
    </li>
  );
}

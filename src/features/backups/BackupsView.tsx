import { useQueryClient } from '@tanstack/react-query';
import { CalendarClock, FolderOpen, Hand, History, ShieldCheck } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { type BackupInfo, type BackupKind, commands } from '../../bindings';
import { formatAge, formatBytes, formatDateTime } from '../../lib/format';
import { useSettings } from '../../lib/settings';
import { errorText, jobErrorText, useJobProgress, useJobWatch } from '../sync/api';
import { btn, danger, GuardButton, JobProgress, primary, Shell } from '../sync/ui';
import { BACKUPS_KEY, useBackupNow, useBackups } from './api';
import { useBackupsUi } from './store';

const KIND_ICON: Record<BackupKind, ReactNode> = {
  beforeChange: <ShieldCheck aria-hidden="true" size={14} />,
  daily: <CalendarClock aria-hidden="true" size={14} />,
  manual: <Hand aria-hidden="true" size={14} />,
};

type Pending = { kind: 'restore' | 'delete'; backup: BackupInfo } | null;

/** Time Machine (SYS-01): every backup of the library, with restore, reveal and delete. */
export function BackupsView() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const queryClient = useQueryClient();
  // Subscribing redraws the dates when the date format changes.
  useSettings();
  const list = useBackups();
  const backupNow = useBackupNow();
  const setStatus = useUi((s) => s.setStatus);
  const restoreJob = useBackupsUi((s) => s.restoreJob);
  const setRestoreJob = useBackupsUi((s) => s.setRestoreJob);
  const progress = useJobProgress(restoreJob);
  const [pending, setPending] = useState<Pending>(null);
  const [error, setError] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [submitting, setSubmitting] = useState<'restore' | 'delete' | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const now = Date.now();
  const busy = restoreJob !== null || creating;
  const backups = list.data ?? [];

  // Success is announced and every query refreshed app-wide (App); this view clears its state and
  // shows a failure next to the list.
  useJobWatch(restoreJob, (job) => {
    setRestoreJob(null);
    void queryClient.invalidateQueries({ queryKey: BACKUPS_KEY });
    if (job.state === 'failed') {
      setError(jobErrorText(t, job));
    }
  });

  // Rows (and the focused button) go away after a delete: focus the page heading, not <body>.
  const refocus = () => requestAnimationFrame(() => requestAnimationFrame(() => headingRef.current?.focus()));

  const create = async () => {
    setError(null);
    setCreating(true);
    await backupNow();
    setCreating(false);
  };

  const reveal = (id: string | null) => {
    commands.backupsReveal(id).catch((e: unknown) => setError(errorText(t, e)));
  };

  const confirm = async () => {
    if (pending === null) {
      return;
    }
    if (submitting !== null) {
      return;
    }
    const { kind, backup } = pending;
    setError(null);
    setSubmitting(kind);
    try {
      if (kind === 'restore') {
        setRestoreJob(await commands.backupsRestore(backup.id));
        setStatus(t('backups.restoreStarted'));
      } else {
        await commands.backupsDelete(backup.id);
        setStatus(t('backups.deleted'));
        await queryClient.invalidateQueries({ queryKey: BACKUPS_KEY });
        refocus();
      }
      setPending(null);
    } catch (e) {
      setError(errorText(t, e));
      setPending(null);
    } finally {
      setSubmitting(null);
    }
  };

  const when = (b: BackupInfo) => (b.at === null ? t('backups.unknownDate') : formatDateTime(b.at, locale));

  return (
    <section aria-labelledby="backups-heading" className="h-full overflow-auto">
      <div className="mx-auto flex max-w-3xl flex-col gap-4 p-6">
        <header className="flex flex-wrap items-start gap-3">
          <div className="min-w-0 flex-1">
            <h1
              id="backups-heading"
              ref={headingRef}
              tabIndex={-1}
              className="font-semibold text-lg outline-none focus-visible:outline-2 focus-visible:outline-focus"
            >
              {t('backups.title')}
            </h1>
            <p className="text-fg-muted">{t('backups.retention')}</p>
          </div>
          <GuardButton className={primary} disabled={busy} onPress={() => void create()}>
            {t('backups.backUpNow')}
          </GuardButton>
          <Button className={btn} onPress={() => reveal(null)}>
            <FolderOpen aria-hidden="true" size={14} />
            {t('backups.openFolder')}
          </Button>
        </header>
        {error !== null && (
          <p role="alert" className="text-danger">
            {error}
          </p>
        )}
        {restoreJob !== null && <JobProgress job={progress} label={t('backups.restoring')} />}
        {list.isError && <p className="text-danger">{t('backups.loadFailed')}</p>}
        {list.isSuccess && backups.length === 0 && (
          <div className="flex flex-col items-start gap-2 rounded-lg border border-border border-dashed p-6">
            <History aria-hidden="true" size={24} className="text-fg-muted" />
            <p className="font-semibold">{t('backups.emptyTitle')}</p>
            <p className="text-fg-muted">{t('backups.emptyHint')}</p>
          </div>
        )}
        {backups.length > 0 && (
          <ul aria-label={t('backups.listLabel')} className="flex flex-col gap-2">
            {backups.map((b) => (
              <li
                key={b.id}
                className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-md border border-border bg-surface px-3 py-2"
              >
                <div className="min-w-0 flex-1">
                  <p className="font-semibold tabular-nums">{when(b)}</p>
                  <p className="flex flex-wrap items-center gap-x-3 text-fg-muted text-xs">
                    {b.at !== null && <span>{formatAge(b.at, now, locale)}</span>}
                    <span className="flex items-center gap-1">
                      {KIND_ICON[b.kind]}
                      {t(`backups.kind.${b.kind}`)}
                    </span>
                    {b.size !== null && <span className="tabular-nums">{formatBytes(b.size, locale)}</span>}
                  </p>
                </div>
                <GuardButton
                  className={btn}
                  disabled={busy}
                  aria-label={t('backups.restoreLabel', { date: when(b) })}
                  onPress={() => setPending({ kind: 'restore', backup: b })}
                >
                  {t('backups.restore')}
                </GuardButton>
                <Button
                  className={btn}
                  aria-label={t('backups.revealLabel', { date: when(b) })}
                  onPress={() => reveal(b.id)}
                >
                  {t('backups.reveal')}
                </Button>
                {b.kind === 'manual' && (
                  <Button
                    className={btn}
                    aria-label={t('backups.deleteLabel', { date: when(b) })}
                    onPress={() => setPending({ kind: 'delete', backup: b })}
                  >
                    {t('backups.delete')}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        )}
      </div>
      <Shell
        open={pending !== null}
        onClose={() => submitting === null && setPending(null)}
        alert
        title={pending?.kind === 'delete' ? t('backups.deleteTitle') : t('backups.restoreTitle')}
      >
        {pending && (
          <>
            <p>
              {pending.kind === 'delete'
                ? t('backups.deleteBody', { date: when(pending.backup) })
                : t('backups.restoreBody', { date: when(pending.backup) })}
            </p>
            <p role="status" className="text-fg-muted">
              {submitting === 'restore'
                ? t('backups.restoreStarting')
                : submitting === 'delete'
                  ? t('backups.deleting')
                  : ''}
            </p>
            <div className="flex justify-end gap-2">
              <GuardButton
                autoFocus
                className={btn}
                disabled={submitting !== null}
                onPress={() => setPending(null)}
              >
                {t('common.cancel')}
              </GuardButton>
              <GuardButton className={danger} disabled={submitting !== null} onPress={() => void confirm()}>
                {pending.kind === 'delete'
                  ? t('backups.deleteConfirm', { date: when(pending.backup) })
                  : t('backups.restoreConfirm', { date: when(pending.backup) })}
              </GuardButton>
            </div>
          </>
        )}
      </Shell>
    </section>
  );
}

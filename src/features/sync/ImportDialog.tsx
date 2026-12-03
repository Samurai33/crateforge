import { useQueryClient } from '@tanstack/react-query';
import { AlertTriangle } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Input, Label, TextField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands } from '../../bindings';
import { formatCount } from '../../lib/format';
import { OUTSIDE_ROOTS_KEY, OutsideRootsNotice } from '../files/components/OutsideRootsNotice';
import { errorText, jobErrorText, openArgs, useJobProgress, useJobWatch, watchJob } from './api';
import { useSyncUi } from './store';
import type { ImportApp, ImportOptions, ImportReport, OpenedSource } from './types';
import {
  btn,
  Facts,
  field,
  formatBytes,
  formatDateTime,
  GuardButton,
  JobProgress,
  MOD_ENTER,
  PrimaryLabel,
  primary,
  Shell,
  Tick,
  useModEnter,
} from './ui';

type Phase = 'reading' | 'ready' | 'importing' | 'done';

/**
 * Import from a DJ app (SYNC-01/03/07/15/21). The native picker already ran; this dialog shows
 * what was picked (SAFE-09: file, folder, last modified, version, counts) before anything is
 * written, then the options, a dry-run preview (SAFE-04) and the import itself.
 */
export function ImportDialog() {
  const importing = useSyncUi((s) => s.importing);
  const setImporting = useSyncUi((s) => s.setImporting);
  const { t } = useTranslation();
  const app = importing?.app;
  return (
    <Shell
      open={importing !== null}
      onClose={() => setImporting(null)}
      title={t('sync.import.title', { app: app ? t(`sync.apps.${app}`) : '' })}
      wide
    >
      {importing && (
        <ImportBody
          key={importing.jobId}
          app={importing.app}
          readJob={importing.jobId}
          onClose={() => setImporting(null)}
        />
      )}
    </Shell>
  );
}

function ImportBody({ app, readJob, onClose }: { app: ImportApp; readJob: number; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const queryClient = useQueryClient();
  const [phase, setPhase] = useState<Phase>('reading');
  const [reading, setReading] = useState<number>(readJob);
  const [importJob, setImportJob] = useState<number | null>(null);
  const [source, setSource] = useState<OpenedSource | null>(null);
  const [opts, setOpts] = useState<ImportOptions>({
    playlistsOnly: false,
    importCues: true,
    keepExistingGrids: true,
    fillEmptyOnly: false,
    folderName: t(`sync.apps.${app}`),
  });
  const [report, setReport] = useState<ImportReport | null>(null);
  const [checking, setChecking] = useState(false);
  const [rerun, setRerun] = useState(0);
  const [cancelling, setCancelling] = useState(false);
  const [cancelled, setCancelled] = useState(false);
  const [error, setError] = useState<string | undefined>(undefined);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const doneRef = useRef<HTMLButtonElement>(null);
  const cancelRef = useRef<HTMLButtonElement>(null);

  const fail = useCallback((e: unknown) => setError(errorText(t, e)), [t]);

  // The read job finished: show what the file contains.
  useJobWatch(phase === 'reading' ? reading : null, (job) => {
    if (job.state !== 'done') {
      setError(job.state === 'failed' ? jobErrorText(t, job) : t('errors.cancelled'));
      return;
    }
    commands.syncSource().then((s) => {
      if (s === null) {
        setError(t('errors.internal'));
        return;
      }
      setSource(s);
      setPhase('ready');
      requestAnimationFrame(() => headingRef.current?.focus());
    }, fail);
  });
  useJobWatch(phase === 'importing' ? importJob : null, (job) => {
    setCancelling(false);
    if (job.state === 'done') {
      setPhase('done');
      void queryClient.invalidateQueries({ queryKey: ['lists'] });
      void queryClient.invalidateQueries({ queryKey: OUTSIDE_ROOTS_KEY });
      useUi.getState().bumpLibrary();
    } else {
      if (job.state === 'failed') {
        setError(jobErrorText(t, job));
      } else {
        setCancelled(true);
      }
      setPhase('ready');
    }
  });
  // Same as the export dialog: the Cancel button is gone, focus goes to Done once it has rendered.
  useEffect(() => {
    if (phase === 'done') {
      doneRef.current?.focus();
    }
  }, [phase]);
  const progress = useJobProgress(phase === 'importing' ? importJob : null);

  // The Import button is replaced while the job runs: keep keyboard focus inside the dialog.
  useEffect(() => {
    if (phase === 'importing') {
      cancelRef.current?.focus();
    }
  }, [phase]);

  const cancelJob = () => {
    if (importJob === null || cancelling) {
      return;
    }
    setCancelling(true);
    commands.jobCancel(importJob).catch((e) => {
      setCancelling(false);
      fail(e);
    });
  };
  /** Hides the dialog; the import keeps running and refreshes the library when it ends. */
  const background = () => {
    if (importJob !== null) {
      watchJob(importJob, (job) => {
        void queryClient.invalidateQueries({ queryKey: ['lists'] });
        const ui = useUi.getState();
        ui.bumpLibrary();
        if (job.state === 'failed') {
          ui.setError(jobErrorText(t, job));
        } else if (job.state === 'cancelled') {
          ui.setStatus(t('sync.import.cancelled'));
        }
      });
    }
    onClose();
  };

  const chooseAgain = () => {
    setError(undefined);
    setReport(null);
    commands.syncOpen(...openArgs(app)).then((id) => {
      if (id !== null) {
        setSource(null);
        setPhase('reading');
        setReading(id);
      }
    }, fail);
  };

  // Dry run (SAFE-04): runs when the file is ready and whenever an option that changes counts does.
  const { playlistsOnly, importCues, keepExistingGrids, fillEmptyOnly } = opts;
  // biome-ignore lint/correctness/useExhaustiveDependencies: folderName doesn't change counts
  useEffect(() => {
    if (phase !== 'ready' || source === null) {
      return;
    }
    let stale = false;
    setChecking(true);
    setError(undefined);
    commands
      .syncImportPreview(opts)
      .then(
        (r) => !stale && setReport(r),
        (e) => !stale && fail(e),
      )
      .finally(() => !stale && setChecking(false));
    return () => {
      stale = true;
    };
  }, [phase, source, playlistsOnly, importCues, keepExistingGrids, fillEmptyOnly, fail, rerun]);

  const canRun = phase === 'ready' && report !== null && !checking && opts.folderName.trim() !== '';
  const run = () => {
    if (!canRun) {
      return;
    }
    setError(undefined);
    setCancelled(false);
    commands.syncImport({ ...opts, folderName: opts.folderName.trim() }).then((id) => {
      setImportJob(id);
      setPhase('importing');
    }, fail);
  };
  const set = (p: Partial<ImportOptions>) => setOpts((o) => ({ ...o, ...p }));
  const n = (v: number) => formatCount(v, locale);

  useModEnter(run, canRun);

  const liveText = (() => {
    if (cancelled) {
      return t('sync.import.cancelled');
    }
    if (phase === 'reading') {
      return error ? '' : t('sync.import.reading');
    }
    if (phase === 'ready') {
      return checking
        ? t('sync.import.checking')
        : report
          ? t('sync.import.summary', { count: report.added, formatted: n(report.added) })
          : '';
    }
    if (phase === 'importing') {
      return cancelling ? t('sync.import.cancelling') : t('sync.import.running');
    }
    return t('sync.import.done');
  })();

  return (
    <div className="flex flex-col gap-3">
      <p className="text-fg-muted">{t('sync.import.intro')}</p>

      {source && (
        <section aria-labelledby="sync-source" className="flex flex-col gap-2">
          <h3
            id="sync-source"
            ref={headingRef}
            tabIndex={-1}
            className="font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus"
          >
            {t('sync.import.source')}
          </h3>
          <Facts
            rows={[
              // Serato's library is a folder (`_Serato_`), not a file.
              [t(source.app === 'serato' ? 'sync.facts.libraryFolder' : 'sync.facts.file'), source.fileName],
              [t(source.app === 'serato' ? 'sync.facts.inside' : 'sync.facts.folder'), source.folder],
              [t('sync.facts.modified'), formatDateTime(source.modified, locale) || t('sync.facts.unknown')],
              [
                t('sync.facts.size'),
                source.size === null ? t('sync.facts.unknown') : formatBytes(source.size, locale),
              ],
              [t('sync.facts.version'), source.version ?? t('sync.facts.unknown')],
              [t('sync.facts.tracks'), n(source.tracks)],
              [t('sync.facts.playlists'), n(source.playlists)],
              [t('sync.facts.streaming'), n(source.streaming)],
              ...(source.analysis
                ? ([
                    [t('sync.facts.cuesRead'), n(source.analysis.cues)],
                    [t('sync.facts.gridsRead'), n(source.analysis.grids)],
                  ] satisfies [string, string][])
                : []),
            ]}
          />
          {source.analysis && source.analysis.notAllowed > 0 && (
            <p className="flex items-start gap-2 break-words">
              <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0 text-fg-muted" />
              <span>
                {t('sync.import.analysisNotAllowed', {
                  count: source.analysis.notAllowed,
                  formatted: n(source.analysis.notAllowed),
                })}
              </span>
            </p>
          )}
          {source.support === 'unknown' && (
            <p className="flex items-start gap-2 rounded-md border border-danger px-2 py-1.5">
              <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0 text-danger" />
              <span>{t('sync.import.unknownVersion')}</span>
            </p>
          )}
        </section>
      )}

      {source && phase !== 'done' && (
        <fieldset className="flex flex-col gap-1 border-0 p-0" disabled={phase === 'importing'}>
          <legend className="mb-1 font-semibold">{t('sync.import.options')}</legend>
          <Tick selected={opts.playlistsOnly} onChange={(v) => set({ playlistsOnly: v })}>
            {t('sync.import.playlistsOnly')}
          </Tick>
          <Tick
            selected={opts.importCues}
            disabled={opts.playlistsOnly}
            onChange={(v) => set({ importCues: v })}
          >
            {t('sync.import.importCues')}
          </Tick>
          <Tick
            selected={opts.keepExistingGrids}
            disabled={opts.playlistsOnly}
            onChange={(v) => set({ keepExistingGrids: v })}
          >
            {t('sync.import.keepGrids')}
          </Tick>
          <Tick
            selected={opts.fillEmptyOnly}
            disabled={opts.playlistsOnly}
            onChange={(v) => set({ fillEmptyOnly: v })}
          >
            {t('sync.import.fillEmpty')}
          </Tick>
          <TextField
            value={opts.folderName}
            onChange={(v) => set({ folderName: v })}
            isInvalid={opts.folderName.trim() === ''}
            className="mt-1 flex max-w-sm flex-col gap-0.5"
          >
            <Label className="text-fg-muted text-xs">{t('sync.import.folderName')}</Label>
            <Input className={field} maxLength={128} />
          </TextField>
        </fieldset>
      )}

      {source && phase === 'ready' && (
        <section aria-labelledby="sync-report" className="flex flex-col gap-1">
          <h3 id="sync-report" className="font-semibold">
            {t('sync.import.preview')}
          </h3>
          {report && (
            <Facts
              rows={[
                [t('sync.report.added'), n(report.added)],
                [t('sync.report.matched'), n(report.matched)],
                [t('sync.report.updated'), n(report.updated)],
                [t('sync.report.playlists'), n(report.playlists)],
                [t('sync.report.entries'), n(report.entries)],
                [t('sync.report.streaming'), n(report.streaming)],
                [t('sync.report.orphans'), n(report.orphans)],
              ]}
            />
          )}
          {report && report.listsUpdated.length > 0 && (
            <p className="text-fg-muted">
              {t('sync.import.listsUpdated', {
                count: report.listsUpdated.length,
                names: new Intl.ListFormat(i18n.language).format(report.listsUpdated),
              })}
            </p>
          )}
        </section>
      )}

      {/* One persistent live region: reading, preview summary, progress, outcome. */}
      <div role="status" className="flex flex-col gap-2 empty:hidden">
        {liveText && <p className={phase === 'done' ? 'font-semibold' : 'text-fg-muted'}>{liveText}</p>}
        {phase === 'importing' && <JobProgress job={progress} label={t('sync.import.progress')} />}
      </div>
      {error && (
        <p role="alert" className="flex items-start gap-2 text-danger">
          <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0" />
          <span>{error}</span>
        </p>
      )}
      {phase !== 'done' && source && <p className="text-fg-muted text-xs">{t('sync.import.backupNote')}</p>}
      {phase === 'done' && <OutsideRootsNotice />}

      <div className="flex flex-wrap justify-end gap-2">
        {phase === 'done' ? (
          <Button ref={doneRef} className={primary} onPress={onClose}>
            {t('common.close')}
          </Button>
        ) : phase === 'importing' ? (
          <>
            <GuardButton ref={cancelRef} className={btn} disabled={cancelling} onPress={cancelJob}>
              {t('common.cancel')}
            </GuardButton>
            <Button className={btn} onPress={background}>
              {t('sync.import.background')}
            </Button>
          </>
        ) : (
          <>
            <Button className={btn} onPress={onClose}>
              {t('common.cancel')}
            </Button>
            {(source !== null || error !== undefined) && (
              <Button className={btn} onPress={chooseAgain}>
                {t('sync.import.chooseAgain')}
              </Button>
            )}
            <GuardButton
              className={btn}
              disabled={phase !== 'ready' || checking}
              onPress={() => setRerun((k) => k + 1)}
            >
              {checking ? t('sync.import.checking') : t('sync.import.previewButton')}
            </GuardButton>
            <GuardButton className={primary} disabled={!canRun} onPress={run} aria-keyshortcuts={MOD_ENTER}>
              <PrimaryLabel>{t('sync.import.run')}</PrimaryLabel>
            </GuardButton>
          </>
        )}
      </div>
    </div>
  );
}

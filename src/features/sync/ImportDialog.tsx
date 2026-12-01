import { useQueryClient } from '@tanstack/react-query';
import { AlertTriangle } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Button, Input, Label, TextField } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands } from '../../bindings';
import { formatCount } from '../../lib/format';
import { errorText, jobErrorText, openArgs, useJobWatch } from './api';
import { useSyncUi } from './store';
import type { ImportApp, ImportOptions, ImportReport, OpenedSource } from './types';
import {
  btn,
  Facts,
  field,
  formatBytes,
  formatDateTime,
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
  const [error, setError] = useState<string | undefined>(undefined);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const doneRef = useRef<HTMLButtonElement>(null);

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
    if (job.state === 'done') {
      setPhase('done');
      void queryClient.invalidateQueries({ queryKey: ['lists'] });
      useUi.getState().bumpLibrary();
      requestAnimationFrame(() => doneRef.current?.focus());
    } else {
      setError(job.state === 'failed' ? jobErrorText(t, job) : t('errors.cancelled'));
      setPhase('ready');
    }
  });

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
    commands.syncImport({ ...opts, folderName: opts.folderName.trim() }).then((id) => {
      setImportJob(id);
      setPhase('importing');
    }, fail);
  };
  const set = (p: Partial<ImportOptions>) => setOpts((o) => ({ ...o, ...p }));
  const n = (v: number) => formatCount(v, locale);

  useModEnter(run, canRun);

  return (
    <div className="flex flex-col gap-3">
      <p className="text-fg-muted">{t('sync.import.intro')}</p>

      {phase === 'reading' && !error && (
        <p role="status" className="text-fg-muted">
          {t('sync.import.reading')}
        </p>
      )}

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
              [t('sync.facts.file'), source.fileName],
              [t('sync.facts.folder'), source.folder],
              [t('sync.facts.modified'), formatDateTime(source.modified, locale) || t('sync.facts.unknown')],
              [
                t('sync.facts.size'),
                source.size === null ? t('sync.facts.unknown') : formatBytes(source.size, locale),
              ],
              [t('sync.facts.version'), source.version ?? t('sync.facts.unknown')],
              [t('sync.facts.tracks'), n(source.tracks)],
              [t('sync.facts.playlists'), n(source.playlists)],
              [t('sync.facts.streaming'), n(source.streaming)],
            ]}
          />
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
          {report ? (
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
          ) : (
            <p role="status" className="text-fg-muted">
              {checking ? t('sync.import.checking') : ''}
            </p>
          )}
        </section>
      )}

      {phase === 'importing' && (
        <p role="status" className="text-fg-muted">
          {t('sync.import.running')}
        </p>
      )}
      {phase === 'done' && (
        <p role="status" className="font-semibold">
          {t('sync.import.done')}
        </p>
      )}
      {error && (
        <p role="alert" className="flex items-start gap-2 text-danger">
          <AlertTriangle aria-hidden="true" size={14} className="mt-1 shrink-0" />
          <span>{error}</span>
        </p>
      )}
      {phase !== 'done' && source && <p className="text-fg-muted text-xs">{t('sync.import.backupNote')}</p>}

      <div className="flex flex-wrap justify-end gap-2">
        {phase === 'done' ? (
          <Button ref={doneRef} className={primary} onPress={onClose}>
            {t('common.close')}
          </Button>
        ) : (
          <>
            <Button className={btn} onPress={onClose}>
              {t('common.cancel')}
            </Button>
            {(source !== null || error !== undefined) && phase !== 'importing' && (
              <Button className={btn} onPress={chooseAgain}>
                {t('sync.import.chooseAgain')}
              </Button>
            )}
            <Button
              className={btn}
              isDisabled={phase !== 'ready' || checking}
              onPress={() => setRerun((k) => k + 1)}
              aria-describedby="sync-report"
            >
              {checking ? t('sync.import.checking') : t('sync.import.previewButton')}
            </Button>
            <Button
              className={primary}
              isDisabled={!canRun}
              onPress={run}
              aria-keyshortcuts="Control+Enter Meta+Enter"
            >
              <PrimaryLabel>{t('sync.import.run')}</PrimaryLabel>
            </Button>
          </>
        )}
      </div>
    </div>
  );
}

import type { TFunction } from 'i18next';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, events, type JobInfo } from '../../bindings';
import { toApiError } from '../../lib/api';
import { useImportFolder } from '../library/useImport';
import { useSyncUi } from './store';
import type { ExportApp, ImportApp } from './types';

/** Message for a rejected command: its error code, never a raw OS string. */
export function errorText(t: TFunction, e: unknown): string {
  return t(`errors.${toApiError(e).code}`, { defaultValue: t('errors.internal') });
}

/** Message for a failed job (`error` is an i18n key). */
export function jobErrorText(t: TFunction, job: JobInfo): string {
  return t(job.error ?? 'errors.internal', { defaultValue: t('errors.internal') });
}

const ENDED = new Set(['done', 'failed', 'cancelled']);

/** Calls `onEnd` once when the job reaches a final state (also if it already had). Returns the stop fn. */
export function watchJob(jobId: number, onEnd: (job: JobInfo) => void): () => void {
  let stopped = false;
  let fired = false;
  let unlisten: (() => void) | undefined;
  const fire = (job: JobInfo) => {
    if (!stopped && !fired && job.id === jobId && ENDED.has(job.state)) {
      fired = true;
      onEnd(job);
    }
  };
  void events.jobUpdated
    .listen((e) => fire(e.payload))
    .then((fn) => {
      if (stopped) {
        fn();
      } else {
        unlisten = fn;
      }
    });
  // The job may have ended before the listener was attached.
  void commands.jobsList().then(
    (list) => {
      const job = list.find((j) => j.id === jobId);
      if (job) {
        fire(job);
      }
    },
    () => undefined,
  );
  return () => {
    stopped = true;
    unlisten?.();
  };
}

/** Calls `onEnd` once when the job reaches a final state (also if it already had). */
export function useJobWatch(jobId: number | null, onEnd: (job: JobInfo) => void): void {
  const latest = useRef(onEnd);
  useEffect(() => {
    latest.current = onEnd;
  });
  useEffect(() => {
    if (jobId === null) {
      return;
    }
    return watchJob(jobId, (job) => latest.current(job));
  }, [jobId]);
}

/** Latest `job-updated` snapshot of one job (null until the first event). */
export function useJobProgress(jobId: number | null): JobInfo | null {
  const [job, setJob] = useState<JobInfo | null>(null);
  useEffect(() => {
    setJob(null);
    if (jobId === null) {
      return;
    }
    let stopped = false;
    let unlisten: (() => void) | undefined;
    void events.jobUpdated
      .listen((e) => {
        if (e.payload.id === jobId) {
          setJob(e.payload);
        }
      })
      .then((fn) => {
        if (stopped) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      stopped = true;
      unlisten?.();
    };
  }, [jobId]);
  return job;
}

/** Entry points shared by the Sync view, the palette and the welcome guide. */
export function useSyncActions() {
  const { t } = useTranslation();
  const setError = useUi((s) => s.setError);
  const importFolder = useImportFolder();
  /** Native picker first; the dialog opens once a file was chosen and is being read. */
  const startImport = useCallback(
    async (app: ImportApp) => {
      try {
        const jobId = await commands.syncOpen(...openArgs(app));
        if (jobId !== null) {
          useSyncUi.getState().setImporting({ app, jobId });
        }
      } catch (e) {
        setError(errorText(t, e));
      }
    },
    [setError, t],
  );
  const startExport = useCallback((app: ExportApp) => useSyncUi.getState().setExporting(app), []);
  const openOptions = useCallback((app: ExportApp) => useSyncUi.getState().setOptions(app), []);
  const openGuide = useCallback(() => useSyncUi.getState().setGuide(true), []);
  return useMemo(
    () => ({ startImport, startExport, openOptions, openGuide, importFolder }),
    [startImport, startExport, openOptions, openGuide, importFolder],
  );
}

/** `syncOpen` arguments: M3U has no DJ app. */
export function openArgs(app: ImportApp): Parameters<typeof commands.syncOpen> {
  return app === 'm3u' ? [null, 'm3u'] : [app, 'library'];
}

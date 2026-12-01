import { useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands, events } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';

export interface FileActions {
  /** Re-checks every track's file (job). */
  checkMissing: () => void;
  /** Asks for a folder and looks for the missing files there (job → review dialog). */
  relocate: () => void;
  openRemap: () => void;
}

/** Missing files, Relocate and drive remap actions (LIB-08/14). Errors go to the live region. */
export function useFileActions(): FileActions {
  const { t } = useTranslation();
  const setStatus = useUi((s) => s.setStatus);
  const setDialog = useUi((s) => s.setDialog);
  return useMemo(() => {
    const report = (e: unknown) => setStatus(t(`errors.${toApiError(e).code}`));
    return {
      checkMissing: () => {
        commands.libraryCheckMissing().then(() => setStatus(t('missing.checkStarted')), report);
      },
      relocate: () => {
        commands.libraryRelocateScan().then((id) => {
          if (id !== null) {
            setStatus(t('relocate.scanning'));
          }
        }, report);
      },
      openRemap: () => setDialog('remap'),
    };
  }, [setDialog, setStatus, t]);
}

/** Opens the review dialog when a Relocate scan finishes (or says it found nothing). */
export function useRelocateEvents(): void {
  const { t, i18n } = useTranslation();
  const setStatus = useUi((s) => s.setStatus);
  const setDialog = useUi((s) => s.setDialog);
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void events.relocatePlanReady
      .listen((e) => {
        const { count } = e.payload;
        if (count === 0) {
          setStatus(t('relocate.noMatches'));
          return;
        }
        setStatus(
          t('relocate.found', { count, formatted: formatCount(count, i18n.resolvedLanguage ?? 'en') }),
        );
        setDialog('relocate');
      })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [i18n, setDialog, setStatus, t]);
}

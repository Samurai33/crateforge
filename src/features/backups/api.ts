import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { type BackupInfo, commands } from '../../bindings';
import { errorText } from '../sync/api';

export const BACKUPS_KEY = ['backups'] as const;

/** Backups, newest first (SYS-01). */
export function useBackups() {
  return useQuery({ queryKey: BACKUPS_KEY, queryFn: () => commands.backupsList() });
}

/** One manual backup at a time, across every trigger (button, palette, menu). */
let backupRunning = false;

/** "Back up now" (manual backup), shared by the Backups view and the palette / menu. */
export function useBackupNow() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  return useCallback(async (): Promise<BackupInfo | null> => {
    if (backupRunning) {
      return null;
    }
    backupRunning = true;
    setStatus(t('backups.creating'));
    try {
      const made = await commands.backupsCreate();
      setStatus(t('backups.created'));
      void queryClient.invalidateQueries({ queryKey: BACKUPS_KEY });
      void queryClient.invalidateQueries({ queryKey: ['health'] });
      return made;
    } catch (e) {
      setError(errorText(t, e));
      return null;
    } finally {
      backupRunning = false;
    }
  }, [queryClient, setError, setStatus, t]);
}

/** "Save diagnostic bundle…" (SYS-10): the native save dialog; `null` when cancelled. */
export function useSaveDiagnostics() {
  const { t } = useTranslation();
  const setStatus = useUi((s) => s.setStatus);
  const setError = useUi((s) => s.setError);
  return useCallback(async (): Promise<string | null> => {
    try {
      const file = await commands.diagnosticsSave();
      if (file !== null) {
        setStatus(t('settings.diagnostics.saved', { file }));
      }
      return file;
    } catch (e) {
      setError(errorText(t, e));
      return null;
    }
  }, [setError, setStatus, t]);
}

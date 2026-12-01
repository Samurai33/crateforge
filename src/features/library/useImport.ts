import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { commands } from '../../bindings';
import { toApiError } from '../../lib/api';

/** Opens the native folder picker (from Rust) and starts the import job (LIB-01). */
export function useImportFolder(): () => Promise<void> {
  const { t } = useTranslation();
  const setStatus = useUi((s) => s.setStatus);
  return useCallback(async () => {
    try {
      const jobId = await commands.libraryImportFolder();
      if (jobId !== null) {
        setStatus(t('import.started'));
      }
    } catch (e) {
      useUi.getState().setError(t(`errors.${toApiError(e).code}`));
    }
  }, [setStatus, t]);
}

import { useQuery, useQueryClient } from '@tanstack/react-query';
import { FolderLock } from 'lucide-react';
import { useState } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands } from '../../../bindings';
import { toApiError } from '../../../lib/api';
import { formatCount } from '../../../lib/format';
import { btn } from '../../sync/ui';

export const OUTSIDE_ROOTS_KEY = ['outsideRoots'] as const;

/**
 * Tracks whose files sit in folders the user hasn't approved (after importing another app's
 * library): they can't play or be checked until a folder is approved. Renders nothing when there
 * are none. The folder is chosen in the native dialog (paths never come from the webview).
 */
export function OutsideRootsNotice() {
  const { t, i18n } = useTranslation();
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const outside = useQuery({ queryKey: OUTSIDE_ROOTS_KEY, queryFn: () => commands.libraryOutsideRoots() });
  const data = outside.data;
  if (!data || data.count === 0) {
    return null;
  }
  const approve = async () => {
    if (busy) {
      return;
    }
    setBusy(true);
    try {
      const next = await commands.libraryApproveFolder();
      if (next) {
        queryClient.setQueryData(OUTSIDE_ROOTS_KEY, next);
        void queryClient.invalidateQueries({ queryKey: ['health'] });
        useUi.getState().setStatus(
          next.count === 0
            ? t('outsideRoots.allApproved')
            : t('outsideRoots.stillOutside', {
                count: next.count,
                formatted: formatCount(next.count, i18n.language),
              }),
        );
      }
    } catch (e) {
      useUi.getState().setError(t(`errors.${toApiError(e).code}`));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-wrap items-start gap-3 rounded-md border border-border-strong bg-surface p-3">
      <FolderLock aria-hidden="true" size={16} className="mt-0.5 shrink-0" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p>
          {t('outsideRoots.text', { count: data.count, formatted: formatCount(data.count, i18n.language) })}
        </p>
        {data.folder && (
          <p className="break-all text-fg-muted text-xs">
            {t('outsideRoots.folder', { folder: data.folder })}
          </p>
        )}
      </div>
      <Button className={btn} aria-disabled={busy} onPress={() => void approve()}>
        {t('outsideRoots.approve')}
      </Button>
    </div>
  );
}

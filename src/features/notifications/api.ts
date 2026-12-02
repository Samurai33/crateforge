import { useQuery } from '@tanstack/react-query';
import { useUi } from '../../app/store';
import { type BatchSummary, commands } from '../../bindings';
import { queryClient } from '../../lib/queryClient';
import { useNotifications } from './store';

/** Query key prefix of everything the notification center reads; invalidate it after any write. */
export const HISTORY_KEY = ['history'] as const;
const LIST_KEY = [...HISTORY_KEY, 'list'] as const;
const LIMIT = 100;

/** The last 100 undo batches, newest first (they survive restarts: they come from the database). */
export function useHistory() {
  return useQuery({ queryKey: LIST_KEY, queryFn: () => commands.historyList(LIMIT) });
}

/** The newest batch that is not undone: the only one Undo can act on (undo is a stack). */
export function undoableId(batches: readonly BatchSummary[] | undefined): number | null {
  return batches?.find((b) => !b.undone)?.id ?? null;
}

/**
 * Announces a finished bulk action: status message for screen readers, plus the inline
 * Undo · Details buttons for the newest batch when that batch is recent (it was this action's).
 */
export async function announceBatch(text: string): Promise<void> {
  useUi.getState().setStatus(text);
  void queryClient.invalidateQueries({ queryKey: HISTORY_KEY });
  try {
    const [newest] = await commands.historyList(1);
    if (
      newest &&
      newest.id !== null &&
      !newest.undone &&
      newest.at !== null &&
      Date.now() - newest.at < 60_000
    ) {
      useNotifications.getState().showInline(text, newest.id, newest.label);
    } else {
      useNotifications.getState().clearInline();
    }
  } catch {
    useNotifications.getState().clearInline();
  }
}

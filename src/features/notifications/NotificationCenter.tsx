import { Bell, Undo2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Dialog, DialogTrigger, Popover } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import { toApiError } from '../../lib/api';
import { formatAge, formatCount, formatDateTime } from '../../lib/format';
import { undoableId, useHistory } from './api';
import { batchLabel } from './labels';
import { useNotifications } from './store';

/** Moves focus to the main view: a control that unmounts must not drop focus on <body> (2.4.3). */
function focusMain() {
  const target = document.querySelector<HTMLElement>('main [role="grid"]') ?? document.querySelector('main');
  target?.focus();
}

const small =
  'flex min-h-6 items-center rounded border border-border-strong px-2 text-xs outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';

/** Toolbar bell (LIB-25): the last 100 undo batches with Undo (newest live one) and Details. */
export function NotificationCenter({ buttonClass }: { buttonClass: string }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const [open, setOpen] = useState(false);
  const history = useHistory();
  const lastSeenAt = useNotifications((s) => s.lastSeenAt);
  const markSeen = useNotifications((s) => s.markSeen);
  const openDetails = useNotifications((s) => s.openDetails);
  const undo = useNotifications((s) => s.undo);
  const details = useNotifications((s) => s.details);
  const bellRef = useRef<HTMLButtonElement>(null);
  const fromBell = useRef(false);
  // The details modal opened from the list: when it closes, focus returns to the bell (the popover is gone).
  useEffect(() => {
    if (details === null && fromBell.current) {
      fromBell.current = false;
      requestAnimationFrame(() => requestAnimationFrame(() => bellRef.current?.focus()));
    }
  }, [details]);
  const batches = history.data ?? [];
  const fresh = batches.filter((b) => (b.at ?? 0) > lastSeenAt).length;
  const canUndo = undoableId(batches);
  const now = Date.now();

  const onOpenChange = (next: boolean) => {
    setOpen(next);
    if (next) {
      markSeen();
    }
  };

  return (
    <DialogTrigger isOpen={open} onOpenChange={onOpenChange}>
      <Button
        ref={bellRef}
        className={`${buttonClass} relative`}
        aria-label={
          fresh > 0
            ? t('notifications.buttonNew', { count: fresh, formatted: formatCount(fresh, locale) })
            : t('notifications.button')
        }
      >
        <Bell aria-hidden="true" size={14} />
        {fresh > 0 && (
          <span
            aria-hidden="true"
            className="min-w-4 rounded-full bg-accent px-1 text-center font-semibold text-accent-contrast text-xs tabular-nums"
          >
            {fresh > 99
              ? t('notifications.many', { formatted: formatCount(99, locale) })
              : formatCount(fresh, locale)}
          </span>
        )}
      </Button>
      <Popover className="max-w-[calc(100vw-1rem)] w-96 rounded-md border border-border-strong bg-surface-raised p-3 shadow-lg">
        <Dialog aria-label={t('notifications.title')} className="outline-none">
          <h2 className="mb-2 font-semibold">{t('notifications.title')}</h2>
          {history.isError ? (
            <p className="text-danger">{t('notifications.loadFailed')}</p>
          ) : batches.length === 0 ? (
            <p className="text-fg-muted">{t('notifications.none')}</p>
          ) : (
            <ul className="flex max-h-96 flex-col gap-2 overflow-auto">
              {batches.map((b) => {
                const label = batchLabel(t, b.label);
                return (
                  <li key={b.id} className="flex flex-col gap-1 rounded-md border border-border p-2">
                    <span className="font-semibold">{label}</span>
                    <span className="text-fg-muted text-xs">
                      <time
                        dateTime={b.at === null ? undefined : new Date(b.at).toISOString()}
                        title={formatDateTime(b.at, locale)}
                      >
                        {b.at === null ? '' : formatAge(b.at, now, locale)}
                      </time>
                      {' · '}
                      {t('notifications.changes', {
                        count: b.changes,
                        formatted: formatCount(b.changes, locale),
                      })}
                      {b.undone && (
                        <span className="ml-1 inline-flex items-center gap-1">
                          {' · '}
                          <Undo2 aria-hidden="true" size={12} />
                          {t('notifications.undone')}
                        </span>
                      )}
                    </span>
                    <span className="flex gap-1">
                      {b.id !== null && b.id === canUndo && (
                        <Button
                          className={small}
                          aria-label={t('notifications.undoLabel', { action: label })}
                          onPress={() => {
                            setOpen(false);
                            void undo?.();
                          }}
                        >
                          {t('notifications.undo')}
                        </Button>
                      )}
                      {b.id !== null && (
                        <Button
                          className={small}
                          aria-label={t('notifications.detailsLabel', { action: label })}
                          onPress={() => {
                            setOpen(false);
                            fromBell.current = true;
                            if (b.id !== null) {
                              openDetails(b.id, b.label);
                            }
                          }}
                        >
                          {t('notifications.details')}
                        </Button>
                      )}
                    </span>
                  </li>
                );
              })}
            </ul>
          )}
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}

/** Status-bar copy of a finished bulk action: message with Undo · Details (LIB-25). */
export function InlineNotice() {
  const { t } = useTranslation();
  const inline = useNotifications((s) => s.inline);
  const clear = useNotifications((s) => s.clearInline);
  const openDetails = useNotifications((s) => s.openDetails);
  const undo = useNotifications((s) => s.undo);
  const history = useHistory();
  const setError = useUi((s) => s.setError);
  if (inline === null) {
    return null;
  }
  const batch = history.data?.find((b) => b.id === inline.batchId);
  // Gone once it was undone, or once something newer sits on top of it (undo would hit that instead).
  const canUndo = batch !== undefined && !batch.undone && undoableId(history.data) === inline.batchId;
  return (
    <div className="mx-3 mt-2 flex items-center gap-2 rounded-md border border-border-strong bg-surface px-3 py-1.5">
      <p className="min-w-0 flex-1">{inline.text}</p>
      {canUndo && (
        <Button
          className={small}
          onPress={() => {
            clear();
            focusMain();
            Promise.resolve(undo?.()).catch((e: unknown) => setError(t(`errors.${toApiError(e).code}`)));
          }}
        >
          {t('notifications.undo')}
        </Button>
      )}
      <Button className={small} onPress={() => openDetails(inline.batchId, inline.label)}>
        {t('notifications.details')}
      </Button>
      <Button
        aria-label={t('common.dismiss')}
        className={small}
        onPress={() => {
          clear();
          focusMain();
        }}
      >
        {t('common.dismiss')}
      </Button>
    </div>
  );
}

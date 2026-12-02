import { useQueryClient } from '@tanstack/react-query';
import { Check } from 'lucide-react';
import { useEffect, useState } from 'react';
import {
  Button,
  Checkbox,
  CheckboxGroup,
  Dialog,
  Heading,
  Label,
  Modal,
  ModalOverlay,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { commands, type EditField } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { FIELD_LABEL, LOCKABLE_FIELDS, targetIds, trackFieldOf } from '../edit/shared';
import { announceBatch } from '../notifications/api';
import { useLocksUi } from './store';

const btn =
  'min-h-8 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

/** "Lock fields of selection…" / "Unlock fields of selection…" (SAFE-08): one undo step. */
export function LockFieldsDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const mode = useLocksUi((s) => s.mode);
  const close = useLocksUi((s) => s.close);
  const queryClient = useQueryClient();
  const [ids, setIds] = useState<number[] | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [error, setError] = useState<string | undefined>(undefined);
  const open = mode !== null;

  // Each opening starts from the current selection with nothing ticked.
  useEffect(() => {
    if (!open) {
      return;
    }
    setPicked([]);
    setError(undefined);
    setIds(null);
    targetIds(false).then(setIds, (e) => setError(t(`errors.${toApiError(e).code}`)));
  }, [open, t]);

  const lock = mode === 'lock';
  const count = ids?.length ?? 0;
  const apply = () => {
    if (ids === null || picked.length === 0) {
      return;
    }
    const fields = [...new Set(picked.map((f) => trackFieldOf(f as EditField)))];
    commands.fieldsSetLocked(ids, fields, lock).then(
      () => {
        void announceBatch(
          t(lock ? 'locks.doneLock' : 'locks.doneUnlock', {
            count,
            formatted: formatCount(count, locale),
          }),
        );
        void queryClient.invalidateQueries({ queryKey: ['track'] });
        close();
      },
      (e) => setError(t(`errors.${toApiError(e).code}`)),
    );
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && close()}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-lg overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {ids === null
              ? t(lock ? 'locks.lockTitleLoading' : 'locks.unlockTitleLoading')
              : t(lock ? 'locks.lockTitle' : 'locks.unlockTitle', {
                  count,
                  formatted: formatCount(count, locale),
                })}
          </Heading>
          {ids !== null && ids.length === 0 ? (
            <p className="text-fg-muted">{t('edit.noSelection')}</p>
          ) : (
            <>
              <p className="text-fg-muted">{t(lock ? 'locks.lockIntro' : 'locks.unlockIntro')}</p>
              <CheckboxGroup value={picked} onChange={setPicked} className="flex flex-col gap-1.5">
                <Label className="sr-only">{t('locks.fields')}</Label>
                <div className="grid grid-cols-2 gap-x-3 gap-y-1">
                  {LOCKABLE_FIELDS.map((f) => (
                    <Checkbox key={f} value={f} className="group flex items-center gap-2">
                      <span className={box}>
                        <Check
                          aria-hidden="true"
                          size={12}
                          className="invisible group-data-[selected]:visible"
                        />
                      </span>
                      {t(FIELD_LABEL[f])}
                    </Checkbox>
                  ))}
                </div>
              </CheckboxGroup>
            </>
          )}
          {error && (
            <p role="alert" className="text-danger">
              {error}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button slot="close" className={btn}>
              {t('common.cancel')}
            </Button>
            <Button
              onPress={apply}
              isDisabled={ids === null || count === 0 || picked.length === 0}
              className={primary}
            >
              {t(lock ? 'locks.applyLock' : 'locks.applyUnlock')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

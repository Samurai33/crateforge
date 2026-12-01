import { useQuery, useQueryClient } from '@tanstack/react-query';
import { ArrowRight, FolderOpen, Trash2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import {
  Button,
  Dialog,
  FieldError,
  Heading,
  Input,
  Label,
  Modal,
  ModalOverlay,
  Text,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands } from '../../../bindings';
import { toApiError } from '../../../lib/api';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';

/**
 * Drive remap (LIB-14): "files that were under E:\Music are now under the folder I pick". The
 * new folder always comes from the native picker; stored paths never change.
 */
export function RemapDialog() {
  const { t } = useTranslation();
  const open = useUi((s) => s.dialog === 'remap');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const queryClient = useQueryClient();
  const rules = useQuery({ queryKey: ['remaps'], queryFn: () => commands.libraryRemaps(), enabled: open });
  const prefix = useQuery({
    queryKey: ['missingPrefix'],
    queryFn: () => commands.libraryMissingPrefix(),
    enabled: open,
    staleTime: 0,
  });
  const [from, setFrom] = useState('');
  const [error, setError] = useState<string | undefined>(undefined);
  // Focus returns here after add/remove (the pressed button disappears or the list changes) and
  // on an error, so keyboard users keep their place and hear the message.
  const input = useRef<HTMLInputElement>(null);
  const focusInput = () => requestAnimationFrame(() => input.current?.focus());
  const invalid = () => {
    setError(t('remap.invalidFrom'));
    setStatus(t('remap.invalidFrom'));
    focusInput();
  };

  // Prefill the old location with the folder all missing files share.
  useEffect(() => {
    if (open && prefix.data) {
      setFrom((f) => f || prefix.data || '');
    }
  }, [open, prefix.data]);

  const add = () => {
    setError(undefined);
    if (from.trim() === '') {
      invalid();
      return;
    }
    commands.libraryRemapAdd(from).then(
      (list) => {
        if (list) {
          queryClient.setQueryData(['remaps'], list);
          setFrom('');
          setStatus(t('remap.added'));
          focusInput();
        }
      },
      (e) => {
        const err = toApiError(e);
        if (err.code === 'invalid_input') {
          invalid();
        } else {
          setStatus(t(`errors.${err.code}`));
        }
      },
    );
  };

  const remove = (ruleFrom: string) => {
    commands.libraryRemapRemove(ruleFrom).then(
      (list) => {
        queryClient.setQueryData(['remaps'], list);
        setStatus(t('remap.removed'));
        focusInput();
      },
      (e) => setStatus(t(`errors.${toApiError(e).code}`)),
    );
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-2xl overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-4 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('remap.title')}
          </Heading>
          <p className="text-fg-muted">{t('remap.intro')}</p>

          <section aria-labelledby="remap-rules" className="flex flex-col gap-2">
            <h3 id="remap-rules" className="font-semibold">
              {t('remap.rules')}
            </h3>
            {(rules.data ?? []).length === 0 ? (
              <p className="text-fg-muted">{t('remap.none')}</p>
            ) : (
              <ul className="flex flex-col gap-1">
                {(rules.data ?? []).map((r) => (
                  <li
                    key={r.from}
                    className="flex items-center gap-2 rounded-md border border-border px-2 py-1"
                  >
                    <span className="flex min-w-0 flex-1 items-center gap-1.5">
                      <span className="truncate" title={r.from}>
                        {r.from}
                      </span>
                      <ArrowRight aria-hidden="true" size={14} className="shrink-0 text-fg-muted" />
                      <span className="sr-only">{t('remap.arrow')}</span>
                      <span className="truncate" title={r.to}>
                        {r.to}
                      </span>
                    </span>
                    <Button
                      onPress={() => remove(r.from)}
                      aria-label={t('remap.remove', { from: r.from })}
                      className="flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
                    >
                      <Trash2 aria-hidden="true" size={14} />
                    </Button>
                  </li>
                ))}
              </ul>
            )}
          </section>

          <div className="flex items-end gap-2">
            <TextField
              value={from}
              onChange={(v) => {
                setFrom(v);
                setError(undefined);
              }}
              isInvalid={error !== undefined}
              className="flex min-w-0 flex-1 flex-col gap-1"
            >
              <Label className="font-semibold">{t('remap.from')}</Label>
              <Input
                ref={input}
                className="min-h-8 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus"
              />
              <Text slot="description" className="text-fg-muted text-xs">
                {t('remap.fromHint')}
              </Text>
              <FieldError className="text-danger text-xs">{error}</FieldError>
            </TextField>
            <Button onPress={add} className={`${btn} mb-5`}>
              <FolderOpen aria-hidden="true" size={14} />
              {t('remap.choose')}
            </Button>
          </div>

          <div className="flex justify-end">
            <Button slot="close" className={btn}>
              {t('remap.close')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

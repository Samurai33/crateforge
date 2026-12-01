import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import {
  Button,
  Dialog,
  FieldError,
  Heading,
  Input,
  Label,
  Modal,
  ModalOverlay,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { commands } from '../../../bindings';
import { toApiError } from '../../../lib/api';

/** Saves the current search + sort + columns as a named view (LIB-03), listed in the sidebar. */
export function SaveViewDialog() {
  const { t } = useTranslation();
  const open = useUi((s) => s.dialog === 'saveView');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const queryClient = useQueryClient();
  const [name, setName] = useState('');
  const [error, setError] = useState<string | undefined>(undefined);

  useEffect(() => {
    if (open) {
      setName('');
      setError(undefined);
    }
  }, [open]);

  const save = () => {
    const { search, sort, columns } = useUi.getState();
    commands.viewsSave({ name, search, sort, columns }).then(
      (list) => {
        queryClient.setQueryData(['views'], list);
        setStatus(t('views.saved', { name: name.trim() }));
        setDialog(null);
      },
      (e) =>
        setError(
          t(toApiError(e).code === 'invalid_input' ? 'views.badName' : `errors.${toApiError(e).code}`),
        ),
    );
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-md overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('views.saveTitle')}
          </Heading>
          <p className="text-fg-muted">{t('views.saveIntro')}</p>
          <form
            className="flex flex-col gap-3"
            onSubmit={(e) => {
              e.preventDefault();
              save();
            }}
          >
            <TextField
              value={name}
              onChange={(v) => {
                setName(v);
                setError(undefined);
              }}
              isInvalid={error !== undefined}
              autoFocus
              className="flex flex-col gap-1"
            >
              <Label className="font-semibold">{t('views.name')}</Label>
              <Input className="min-h-8 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus" />
              <FieldError className="text-danger text-xs">{error}</FieldError>
            </TextField>
            <div className="flex justify-end gap-2">
              <Button
                slot="close"
                className="min-h-8 rounded-md border border-border-strong px-3 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
              >
                {t('relocate.cancel')}
              </Button>
              <Button
                type="submit"
                className="min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2"
              >
                {t('views.save')}
              </Button>
            </div>
          </form>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

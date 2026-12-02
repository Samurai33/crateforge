import { useQuery } from '@tanstack/react-query';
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
import { useUi } from '../../app/store';
import { commands, type TrackField } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { targetIds } from '../edit/shared';
import { fieldLabel } from '../notifications/labels';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const box =
  'flex size-4 shrink-0 items-center justify-center rounded border border-border-strong bg-bg group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus group-data-[selected]:bg-selection';

function Tick({ value, children }: { value?: string; children: string }) {
  return (
    <Checkbox {...(value === undefined ? {} : { value })} className="group flex items-center gap-2">
      <span className={box}>
        <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
      </span>
      {children}
    </Checkbox>
  );
}

/** "Reload tags from file…" (LIB-19): pick the fields to re-read from the files of the selection. */
export function ReloadTagsDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const open = useUi((s) => s.dialog === 'reloadTags');
  const setDialog = useUi((s) => s.setDialog);
  const selectionCount = useUi((s) => s.selection.length);
  const [picked, setPicked] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const fields = useQuery({
    queryKey: ['reloadable-fields'],
    queryFn: () => commands.tracksReloadableFields(),
    enabled: open,
    staleTime: Number.POSITIVE_INFINITY,
  });
  const all = fields.data ?? [];

  useEffect(() => {
    if (open) {
      setPicked([]);
      setError(null);
      setBusy(false);
    }
  }, [open]);

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const ids = await targetIds(false);
      if (ids.length === 0) {
        setError(t('edit.noSelection'));
        setBusy(false);
        return;
      }
      await commands.tracksReloadTags(ids, picked as TrackField[]);
      useUi
        .getState()
        .setStatus(t('reload.started', { count: ids.length, formatted: formatCount(ids.length, locale) }));
      setDialog(null);
    } catch (e) {
      setError(t(`errors.${toApiError(e).code}`));
      setBusy(false);
    }
  };

  const allPicked = all.length > 0 && picked.length === all.length;

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-lg overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('reload.title')}
          </Heading>
          <p>
            {t('reload.intro', {
              count: selectionCount,
              formatted: formatCount(selectionCount, locale),
            })}
          </p>
          <p className="text-fg-muted">{t('reload.explain')}</p>
          <Checkbox
            isSelected={allPicked}
            isIndeterminate={picked.length > 0 && !allPicked}
            onChange={(on) => setPicked(on ? all : [])}
            className="group flex items-center gap-2 font-semibold"
          >
            <span className={box}>
              <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
            </span>
            {t('reload.all')}
          </Checkbox>
          <CheckboxGroup value={picked} onChange={setPicked} className="flex flex-col gap-2">
            <Label className="sr-only">{t('reload.fields')}</Label>
            <div className="grid grid-cols-2 gap-x-4 gap-y-1.5">
              {all.map((f) => (
                <Tick key={f} value={f}>
                  {fieldLabel(t, f)}
                </Tick>
              ))}
            </div>
          </CheckboxGroup>
          {fields.isError && <p className="text-danger">{t('reload.loadFailed')}</p>}
          <div role="status" className="min-h-5">
            {error && <p className="text-danger">{error}</p>}
          </div>
          <div className="flex justify-end gap-2">
            <Button slot="close" className={btn}>
              {t('common.cancel')}
            </Button>
            <Button className={primary} isDisabled={picked.length === 0 || busy} onPress={() => void run()}>
              {t('reload.run', { count: picked.length, formatted: formatCount(picked.length, locale) })}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

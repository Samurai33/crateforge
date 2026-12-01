import { ChevronDown } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import {
  Button,
  Dialog,
  Heading,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  Modal,
  ModalOverlay,
  Popover,
  Select,
  SelectValue,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../app/store';
import {
  type BulkEdit,
  type BulkPreview_Serialize as BulkPreview,
  commands,
  type EditField,
  type FieldSummary,
} from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { FIELD_LABEL, PreviewList, PreviewStatus, TEXT_FIELDS, targetIds } from './shared';

type Mode = 'keep' | 'set' | 'clear' | 'prepend' | 'append';
const TEXT_MODES: Mode[] = ['keep', 'set', 'clear', 'prepend', 'append'];
const VALUE_MODES: Mode[] = ['keep', 'set', 'clear'];

interface Row {
  mode: Mode;
  value: string;
}

const btn =
  'min-h-8 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';

/** Bulk edit (TAG-01): per field keep / set / clear / add before / add after, preview, apply. */
export function BulkEditDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const open = useUi((s) => s.dialog === 'bulkEdit');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const [ids, setIds] = useState<number[]>([]);
  const [summary, setSummary] = useState<FieldSummary[]>([]);
  const [rows, setRows] = useState<Partial<Record<EditField, Row>>>({});
  const [preview, setPreview] = useState<BulkPreview | null>(null);
  const [error, setError] = useState<string | undefined>(undefined);

  const report = (e: unknown) => {
    const code = toApiError(e).code;
    setError(t(code === 'invalid_input' ? 'edit.invalid.generic' : `errors.${code}`));
  };

  // Each opening starts fresh from the current selection.
  // biome-ignore lint/correctness/useExhaustiveDependencies: reload only when the dialog opens
  useEffect(() => {
    if (!open) {
      return;
    }
    setRows({});
    setPreview(null);
    setError(undefined);
    setSummary([]);
    targetIds(false).then((list) => {
      setIds(list);
      if (list.length > 0) {
        commands.tracksFieldSummary(list).then(setSummary, report);
      }
    }, report);
  }, [open]);

  const edits = useMemo<BulkEdit[]>(
    () =>
      Object.entries(rows).flatMap(([field, row]): BulkEdit[] => {
        if (!row || row.mode === 'keep') {
          return [];
        }
        const f = field as EditField;
        switch (row.mode) {
          case 'clear':
            return [{ field: f, op: { mode: 'clear' } }];
          case 'set':
            return [{ field: f, op: { mode: 'set', value: row.value } }];
          case 'prepend':
            return row.value === '' ? [] : [{ field: f, op: { mode: 'prepend', value: row.value } }];
          case 'append':
            return row.value === '' ? [] : [{ field: f, op: { mode: 'append', value: row.value } }];
        }
        return [];
      }),
    [rows],
  );

  const update = (field: EditField, patch: Partial<Row>) => {
    setRows((r) => ({ ...r, [field]: { mode: 'keep', value: '', ...r[field], ...patch } }));
    setPreview(null);
    setError(undefined);
  };

  const runPreview = () => {
    setError(undefined);
    commands.tracksBulkPreview(ids, edits).then(setPreview, report);
  };

  const apply = () => {
    commands.tracksBulkApply(ids, edits).then(() => {
      setStatus(t('edit.bulkStarted'));
      setDialog(null);
    }, report);
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-3xl overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('edit.bulkTitle', { count: ids.length, formatted: formatCount(ids.length, locale) })}
          </Heading>
          {ids.length === 0 ? (
            <p className="text-fg-muted">{t('edit.noSelection')}</p>
          ) : (
            <>
              <p className="text-fg-muted">{t('edit.bulkIntro')}</p>
              <div className="grid grid-cols-[minmax(7rem,auto)_minmax(8rem,auto)_1fr] items-center gap-x-2 gap-y-1.5">
                {summary.map((s) => {
                  const row = rows[s.field] ?? { mode: 'keep', value: '' };
                  const label = t(FIELD_LABEL[s.field]);
                  const modes = TEXT_FIELDS.includes(s.field) ? TEXT_MODES : VALUE_MODES;
                  const needsValue = row.mode !== 'keep' && row.mode !== 'clear';
                  return (
                    <div key={s.field} className="contents">
                      <span id={`bulk-${s.field}`} className="truncate">
                        {label}
                      </span>
                      <Select
                        aria-label={t('edit.modeFor', { field: label })}
                        selectedKey={row.mode}
                        onSelectionChange={(k) => update(s.field, { mode: k as Mode })}
                      >
                        <Button className={`${btn} flex w-full items-center justify-between gap-1`}>
                          <SelectValue />
                          <ChevronDown aria-hidden="true" size={14} />
                        </Button>
                        <Popover className="min-w-(--trigger-width) rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg">
                          <ListBox className="outline-none">
                            {modes.map((m) => (
                              <ListBoxItem
                                key={m}
                                id={m}
                                className="cursor-default rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg"
                              >
                                {t(`edit.mode.${m}`)}
                              </ListBoxItem>
                            ))}
                          </ListBox>
                        </Popover>
                      </Select>
                      <TextField
                        value={row.value}
                        onChange={(v) => update(s.field, { value: v })}
                        isDisabled={!needsValue}
                      >
                        <Label className="sr-only">{t('edit.valueFor', { field: label })}</Label>
                        <Input
                          placeholder={s.mixed ? t('edit.mixed') : (s.value ?? '')}
                          className="min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus disabled:opacity-60"
                        />
                      </TextField>
                    </div>
                  );
                })}
              </div>
              {error && (
                <p role="alert" className="text-danger">
                  {error}
                </p>
              )}
              <PreviewStatus preview={preview} />
              {preview && <PreviewList preview={preview} />}
            </>
          )}
          <div className="flex justify-end gap-2">
            <Button slot="close" className={btn}>
              {t('common.cancel')}
            </Button>
            <Button onPress={runPreview} isDisabled={edits.length === 0 || ids.length === 0} className={btn}>
              {t('edit.preview.button')}
            </Button>
            <Button
              onPress={apply}
              isDisabled={preview === null || preview.changes === 0}
              className={primary}
            >
              {t('edit.apply')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

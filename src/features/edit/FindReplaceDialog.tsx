import { Check } from 'lucide-react';
import { useEffect, useState } from 'react';
import {
  Button,
  Checkbox,
  CheckboxGroup,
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
import { useUi } from '../../app/store';
import { type BulkPreview_Serialize as BulkPreview, commands, type EditField } from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount } from '../../lib/format';
import { FIELD_LABEL, PreviewList, PreviewStatus, TEXT_FIELDS, targetIds } from './shared';

const DEFAULT_FIELDS: EditField[] = ['title', 'artist', 'remixer', 'album', 'label', 'genre'];
const btn =
  'min-h-8 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const input =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus data-[invalid]:border-danger';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

/**
 * Find & replace across fields (TAG-02), on the selected tracks — or every track in the current
 * list when nothing is selected. Literal by default; regex with `$1` groups when asked.
 */
export function FindReplaceDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const open = useUi((s) => s.dialog === 'findReplace');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const [ids, setIds] = useState<number[]>([]);
  const [scopeAll, setScopeAll] = useState(false);
  const [find, setFind] = useState('');
  const [replaceWith, setReplaceWith] = useState('');
  const [fields, setFields] = useState<string[]>(DEFAULT_FIELDS);
  const [regex, setRegex] = useState(false);
  const [matchCase, setMatchCase] = useState(false);
  const [preview, setPreview] = useState<BulkPreview | null>(null);
  const [findError, setFindError] = useState<string | undefined>(undefined);

  // Each opening starts fresh from the current selection (or the whole list).
  useEffect(() => {
    if (!open) {
      return;
    }
    setPreview(null);
    setFindError(undefined);
    setScopeAll(useUi.getState().selection.length === 0);
    targetIds(true).then(setIds, () => setIds([]));
  }, [open]);

  const edits = fields.map((f) => ({
    field: f as EditField,
    op: { mode: 'replace' as const, find, with: replaceWith, regex, matchCase },
  }));
  // Errors stay in the dialog: while it's open the app's live region is hidden from assistive tech.
  const [error, setError] = useState<string | undefined>(undefined);
  const changed = () => {
    setPreview(null);
    setFindError(undefined);
    setError(undefined);
  };
  const report = (e: unknown) => {
    const code = toApiError(e).code;
    if (code === 'invalid_input') {
      setFindError(t(regex ? 'edit.find.badRegex' : 'edit.invalid.generic'));
    } else {
      setError(t(`errors.${code}`));
    }
  };

  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && setDialog(null)}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-2xl overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t('edit.find.title')}
          </Heading>
          <p className="text-fg-muted">
            {t(scopeAll ? 'edit.find.scopeAll' : 'edit.find.scopeSelected', {
              count: ids.length,
              formatted: formatCount(ids.length, locale),
            })}
          </p>
          <TextField
            value={find}
            onChange={(v) => {
              setFind(v);
              changed();
            }}
            isInvalid={findError !== undefined}
            autoFocus
            className="flex flex-col gap-1"
          >
            <Label className="font-semibold">{t('edit.find.find')}</Label>
            <Input className={input} />
            <FieldError className="text-danger text-xs">{findError}</FieldError>
          </TextField>
          <TextField
            value={replaceWith}
            onChange={(v) => {
              setReplaceWith(v);
              changed();
            }}
            className="flex flex-col gap-1"
          >
            <Label className="font-semibold">{t('edit.find.replace')}</Label>
            <Input className={input} />
          </TextField>
          <div className="flex flex-wrap gap-4">
            <Checkbox
              isSelected={regex}
              onChange={(v) => {
                setRegex(v);
                changed();
              }}
              className="group flex items-center gap-2"
            >
              <span className={box}>
                <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
              </span>
              {t('edit.find.regex')}
            </Checkbox>
            <Checkbox
              isSelected={matchCase}
              onChange={(v) => {
                setMatchCase(v);
                changed();
              }}
              className="group flex items-center gap-2"
            >
              <span className={box}>
                <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
              </span>
              {t('edit.find.matchCase')}
            </Checkbox>
          </div>
          <CheckboxGroup
            value={fields}
            onChange={(v) => {
              setFields(v);
              changed();
            }}
            className="flex flex-col gap-1"
          >
            <Label className="font-semibold">{t('edit.find.fields')}</Label>
            <div className="grid grid-cols-2 gap-1 sm:grid-cols-3">
              {TEXT_FIELDS.map((f) => (
                <Checkbox key={f} value={f} className="group flex items-center gap-2">
                  <span className={box}>
                    <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
                  </span>
                  {t(FIELD_LABEL[f])}
                </Checkbox>
              ))}
            </div>
          </CheckboxGroup>
          <PreviewStatus preview={preview} />
          {preview && <PreviewList preview={preview} />}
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
              onPress={() => commands.tracksBulkPreview(ids, edits).then(setPreview, report)}
              isDisabled={find === '' || fields.length === 0 || ids.length === 0}
              className={btn}
            >
              {t('edit.preview.button')}
            </Button>
            <Button
              onPress={() =>
                commands.tracksBulkApply(ids, edits).then(() => {
                  setStatus(t('edit.bulkStarted'));
                  setDialog(null);
                }, report)
              }
              isDisabled={preview === null || preview.changes === 0}
              className="min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50"
            >
              {t('edit.find.replaceAll')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

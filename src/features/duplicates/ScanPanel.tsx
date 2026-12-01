import { Check, ChevronDown, Plus, ScanSearch, X } from 'lucide-react';
import { type ReactNode, type RefObject, useRef, useState } from 'react';
import {
  Button,
  Checkbox,
  CheckboxGroup,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  NumberField,
  Popover,
  Select,
  SelectValue,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import type { EditField, ScanKind } from '../../bindings';
import { FIELD_LABEL } from '../edit/shared';
import { defaultThreshold, KINDS, type ScanForm, TAG_FIELDS } from './options';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'flex min-h-8 items-center gap-1.5 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const iconBtn =
  'flex h-6 min-w-6 items-center justify-center rounded-md border border-border-strong outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';
const field =
  'min-h-8 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus';
const option =
  'flex cursor-default items-center gap-2 rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg data-[selected]:font-semibold';

/** Scan options (DD-01/02/06): what to compare and how strictly, plus reference/excluded folders. */
export function ScanPanel({
  form,
  onChange,
  onScan,
  scanning,
  scanRef,
  onCancel,
  progress,
  onQuickFixes,
}: {
  form: ScanForm;
  onChange: (form: ScanForm) => void;
  onScan: () => void;
  scanning: boolean;
  scanRef: RefObject<HTMLButtonElement | null>;
  onCancel: () => void;
  progress: string;
  onQuickFixes: () => void;
}) {
  const { t } = useTranslation();
  const worded = form.kind !== 'exact';
  const set = (patch: Partial<ScanForm>) => onChange({ ...form, ...patch });
  return (
    <details open className="border-border border-t px-3 py-2">
      <summary className="min-h-6 cursor-default rounded-sm font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus">
        {t('dupes.scan.title')}
      </summary>
      <div className="flex flex-wrap items-end gap-x-4 gap-y-3 pt-2">
        <Select
          selectedKey={form.kind}
          onSelectionChange={(k) => {
            const kind = String(k) as ScanKind;
            set({ kind, threshold: defaultThreshold(kind) });
          }}
          className="flex flex-col gap-1"
        >
          <Label className="font-semibold">{t('dupes.scan.kind')}</Label>
          <Button className="flex min-h-8 min-w-48 items-center justify-between gap-1 rounded-md border border-border-strong bg-bg px-2 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus">
            <SelectValue className="truncate" />
            <ChevronDown aria-hidden="true" size={14} className="shrink-0" />
          </Button>
          <Popover className="min-w-(--trigger-width) rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg">
            <ListBox className="max-h-72 overflow-auto outline-none">
              {KINDS.map((k) => (
                <ListBoxItem key={k} id={k} textValue={t(`dupes.kind.${k}`)} className={option}>
                  {t(`dupes.kind.${k}`)}
                </ListBoxItem>
              ))}
            </ListBox>
          </Popover>
        </Select>
        {worded && (
          <>
            <NumberField
              value={form.threshold}
              onChange={(v) => set({ threshold: Number.isNaN(v) ? defaultThreshold(form.kind) : v })}
              minValue={50}
              maxValue={100}
              className="flex flex-col gap-1"
            >
              <Label className="font-semibold">{t('dupes.scan.threshold')}</Label>
              <Input className={`${field} w-24`} />
            </NumberField>
            <NumberField
              value={form.toleranceSec}
              onChange={(v) => set({ toleranceSec: Number.isNaN(v) ? 0 : v })}
              minValue={0}
              maxValue={3600}
              className="flex flex-col gap-1"
            >
              <Label className="font-semibold">{t('dupes.scan.tolerance')}</Label>
              <Input className={`${field} w-24`} />
            </NumberField>
            <div className="flex flex-col gap-1.5">
              <Tick selected={form.wordWeighting} onChange={(v) => set({ wordWeighting: v })}>
                {t('dupes.scan.weighting')}
              </Tick>
              <Tick selected={form.similarWords} onChange={(v) => set({ similarWords: v })}>
                {t('dupes.scan.similar')}
              </Tick>
            </div>
          </>
        )}
        <Button ref={scanRef} className={primary} onPress={onScan}>
          <ScanSearch aria-hidden="true" size={14} />
          {scanning ? t('dupes.scan.scanning') : t('dupes.scan.start')}
        </Button>
        {scanning && (
          <Button className={btn} onPress={onCancel}>
            {t('dupes.scan.cancel')}
          </Button>
        )}
        <Button className={btn} onPress={onQuickFixes}>
          {t('dupes.scan.openFixes')}
        </Button>
      </div>
      <p className="pt-2 text-fg-muted text-xs">{t('dupes.scan.fixesHint')}</p>
      {worded && (
        <p className="text-fg-muted text-xs">
          {t('dupes.scan.toleranceHint')} {form.similarWords ? t('dupes.scan.similarHint') : ''}
        </p>
      )}
      <p role="status" className="min-h-4 text-fg-muted text-xs">
        {scanning ? progress : ''}
      </p>
      {form.kind === 'tags' && (
        <CheckboxGroup
          value={form.tags}
          onChange={(v) => set({ tags: v as EditField[] })}
          className="flex flex-wrap items-center gap-x-4 gap-y-1 pb-2"
        >
          <Label className="font-semibold">{t('dupes.scan.tagFields')}</Label>
          {TAG_FIELDS.map((f) => (
            <Checkbox key={f} value={f} className="group flex items-center gap-2">
              <span className={box}>
                <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
              </span>
              {t(FIELD_LABEL[f])}
            </Checkbox>
          ))}
        </CheckboxGroup>
      )}
      <div className="flex flex-wrap gap-x-8 gap-y-3">
        <FolderList
          title={t('dupes.scan.reference')}
          hint={t('dupes.scan.referenceHint')}
          folders={form.referenceFolders}
          onChange={(referenceFolders) => set({ referenceFolders })}
        />
        <FolderList
          title={t('dupes.scan.excluded')}
          hint={t('dupes.scan.excludedHint')}
          folders={form.excludedFolders}
          onChange={(excludedFolders) => set({ excludedFolders })}
        />
      </div>
    </details>
  );
}

function Tick({
  selected,
  onChange,
  children,
}: {
  selected: boolean;
  onChange: (v: boolean) => void;
  children: ReactNode;
}) {
  return (
    <Checkbox isSelected={selected} onChange={onChange} className="group flex items-center gap-2">
      <span className={box}>
        <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
      </span>
      {children}
    </Checkbox>
  );
}

/** A plain list of folder paths: type one, press Add or Enter; each can be removed. */
function FolderList({
  title,
  hint,
  folders,
  onChange,
}: {
  title: string;
  hint: string;
  folders: string[];
  onChange: (folders: string[]) => void;
}) {
  const { t } = useTranslation();
  const [text, setText] = useState('');
  const inputRef = useRef<HTMLInputElement>(null);
  const add = () => {
    const v = text.trim();
    if (v !== '' && !folders.includes(v)) {
      onChange([...folders, v]);
    }
    setText('');
    inputRef.current?.focus();
  };
  return (
    <div className="flex min-w-64 max-w-md flex-1 flex-col gap-1">
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          add();
        }}
      >
        <TextField value={text} onChange={setText} className="flex min-w-0 flex-1 flex-col gap-1">
          <Label className="font-semibold">{title}</Label>
          <Input ref={inputRef} className={field} placeholder={t('dupes.scan.folderPlaceholder')} />
        </TextField>
        <Button type="submit" className={btn} isDisabled={text.trim() === ''}>
          <Plus aria-hidden="true" size={14} />
          {t('dupes.scan.add')}
        </Button>
      </form>
      <p className="text-fg-muted text-xs">{hint}</p>
      {folders.length > 0 && (
        <ul className="flex flex-col gap-1">
          {folders.map((f) => (
            <li key={f} className="flex items-center gap-2">
              <span className="min-w-0 flex-1 break-all">{f}</span>
              <Button
                className={iconBtn}
                aria-label={t('dupes.scan.remove', { folder: f })}
                onPress={() => {
                  onChange(folders.filter((x) => x !== f));
                  inputRef.current?.focus();
                }}
              >
                <X aria-hidden="true" size={14} />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

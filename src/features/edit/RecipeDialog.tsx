import { useQuery } from '@tanstack/react-query';
import { ArrowDown, ArrowUp, ChevronDown, Plus, Trash2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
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
  type CaseMode,
  commands,
  type RecipeChange_Serialize as RecipeChange,
  type RecipeField,
  type RecipePreview_Serialize as RecipePreview,
  type RecipeStep_Deserialize as RecipeStep,
  type TextPreset,
} from '../../bindings';
import { toApiError } from '../../lib/api';
import { formatCount, formatDate } from '../../lib/format';
import { FIELD_LABEL, LockedNote, targetIds } from './shared';

const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const primary =
  'min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50';
const icon =
  'flex min-h-8 min-w-8 items-center justify-center rounded-md text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-40';
const input =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus';

type Op = RecipeStep['op'];
const OPS: Op[] = [
  'copy',
  'move',
  'merge',
  'swap',
  'split',
  'prefix',
  'suffix',
  'case',
  'text',
  'number',
  'hashtagTags',
  'replaceTag',
  'clearTags',
  'markIncoming',
  'removeFromPlaylists',
  'dateAddedFromFile',
];
const TEXT: RecipeField[] = [
  'title',
  'artist',
  'remixer',
  'album',
  'album_artist',
  'label',
  'genre',
  'composer',
  'grouping',
  'comment',
];
const NUMBER: RecipeField[] = ['year', 'track_no', 'disc_no', 'bpm', 'rating', 'energy'];
const ALL: RecipeField[] = [...TEXT, ...NUMBER];
const CASES: CaseMode[] = ['title', 'sentence', 'upper', 'lower'];
const PRESETS: TextPreset[] = ['removeBrackets', 'removeEmoji', 'removeSpecialChars', 'removeExtension'];

/** A new step of each kind, with sensible defaults. */
function newStep(op: Op): RecipeStep {
  switch (op) {
    case 'copy':
    case 'move':
      return { op, from: 'title', to: 'comment' };
    case 'merge':
      return { op, from: 'remixer', to: 'title', separator: ' - ' };
    case 'swap':
      return { op, a: 'artist', b: 'title' };
    case 'split':
      return { op, field: 'title', separator: ' - ', into: 'comment' };
    case 'prefix':
    case 'suffix':
      return { op, field: 'title', text: '' };
    case 'case':
      return { op, field: 'title', mode: 'title' };
    case 'text':
      return { op, field: 'title', preset: 'removeBrackets' };
    case 'number':
      return { op, field: 'bpm', delta: 1 };
    case 'hashtagTags':
      return { op, field: 'comment', category: '' };
    case 'replaceTag':
      return { op, from: 0, to: 0 };
    case 'clearTags':
      return { op, category: null };
    case 'markIncoming':
      return { op, on: true };
    case 'removeFromPlaylists':
      return { op };
    case 'dateAddedFromFile':
      return { op };
  }
}

/** Steps the backend would refuse, caught before asking it. */
function incomplete(s: RecipeStep): boolean {
  switch (s.op) {
    case 'prefix':
    case 'suffix':
      return s.text === '';
    case 'split':
      return s.separator === '';
    case 'hashtagTags':
      return s.category.trim() === '';
    case 'replaceTag':
      return !s.from || !s.to || s.from === s.to;
    case 'number':
      return s.delta === null || !Number.isFinite(s.delta) || s.delta === 0;
    default:
      return false;
  }
}

/**
 * Edit recipe (TAG-10): an ordered list of steps run over the selected tracks — fields, text,
 * numbers, custom tags, Incoming, playlists, date added. Preview shows exactly what changes;
 * apply is one undoable action.
 */
export function RecipeDialog() {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const open = useUi((s) => s.dialog === 'recipe');
  const setDialog = useUi((s) => s.setDialog);
  const setStatus = useUi((s) => s.setStatus);
  const [ids, setIds] = useState<number[]>([]);
  // Each step carries an id so React keeps its inputs when steps move.
  const [items, setItems] = useState<{ id: number; step: RecipeStep }[]>([]);
  const nextId = useRef(1);
  const steps = items.map((x) => x.step);
  const [adding, setAdding] = useState<Op>('copy');
  const [preview, setPreview] = useState<RecipePreview | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | undefined>(undefined);
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList(), enabled: open });

  const report = (e: unknown) => {
    const err = toApiError(e);
    setError(err.code === 'invalid_input' ? t('recipe.invalid') : t(`errors.${err.code}`));
  };

  // biome-ignore lint/correctness/useExhaustiveDependencies: reload only when the dialog opens
  useEffect(() => {
    if (!open) {
      return;
    }
    setItems([]);
    setPreview(null);
    setError(undefined);
    targetIds(false).then(setIds, report);
  }, [open]);

  const change = (next: { id: number; step: RecipeStep }[]) => {
    setItems(next);
    setPreview(null);
    setError(undefined);
  };
  const patch = (i: number, p: Partial<RecipeStep>) =>
    change(items.map((x, j) => (j === i ? { ...x, step: { ...x.step, ...p } as RecipeStep } : x)));
  // Moving or removing a step can unmount or disable the focused button: name the control that
  // should get focus next and focus it once the list has re-rendered (2.4.3).
  const [focusNext, setFocusNext] = useState<string | null>(null);
  useEffect(() => {
    if (focusNext !== null) {
      document.getElementById(focusNext)?.focus();
      setFocusNext(null);
    }
  }, [focusNext]);
  const move = (i: number, by: -1 | 1) => {
    const next = [...items];
    const [s] = next.splice(i, 1);
    if (s) {
      const j = i + by;
      next.splice(j, 0, s);
      change(next);
      const atEdge = (by === -1 && j === 0) || (by === 1 && j === next.length - 1);
      const dir = by === -1 ? (atEdge ? 'down' : 'up') : atEdge ? 'up' : 'down';
      setFocusNext(next.length > 1 ? `recipe-step-${s.id}-${dir}` : `recipe-step-${s.id}-remove`);
    }
  };
  const remove = (i: number) => {
    const next = items.filter((_, j) => j !== i);
    change(next);
    const after = next[i] ?? next[i - 1];
    setFocusNext(after ? `recipe-step-${after.id}-remove` : 'recipe-add');
  };
  const ready = ids.length > 0 && steps.length > 0 && !steps.some(incomplete);

  const runPreview = () => {
    setBusy(true);
    commands
      .recipePreview(ids, steps)
      .then(setPreview, report)
      .finally(() => setBusy(false));
  };
  const apply = () => {
    commands.recipeApply(ids, steps).then(() => {
      setStatus(t('recipe.started'));
      setDialog(null);
    }, report);
  };

  const fieldOptions = (list: RecipeField[]) => list.map((f) => ({ id: f, label: t(FIELD_LABEL[f]) }));
  const tagOptions = (tags.data ?? []).flatMap((c) =>
    c.tags.map((g) => ({ id: String(g.id), label: t('recipe.tagName', { category: c.name, tag: g.name }) })),
  );
  const categoryOptions = [
    { id: 'all', label: t('recipe.allCategories') },
    ...(tags.data ?? []).map((c) => ({ id: String(c.id), label: c.name })),
  ];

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
            {t('recipe.title', { count: ids.length, formatted: formatCount(ids.length, locale) })}
          </Heading>
          {ids.length === 0 ? (
            <p className="text-fg-muted">{t('edit.noSelection')}</p>
          ) : (
            <>
              <p className="text-fg-muted">{t('recipe.intro')}</p>
              {steps.length > 0 && (
                <ol className="flex flex-col gap-2">
                  {items.map(({ id, step: s }, i) => (
                    <li
                      key={id}
                      className="flex flex-wrap items-end gap-2 rounded-md border border-border bg-surface p-2"
                    >
                      <span className="min-h-8 self-center font-semibold tabular-nums">
                        {t('recipe.stepNumber', { n: i + 1 })}
                      </span>
                      <span className="min-h-8 self-center">{t(`recipe.ops.${s.op}`)}</span>
                      <StepFields
                        step={s}
                        n={i + 1}
                        patch={(p) => patch(i, p)}
                        fieldOptions={fieldOptions}
                        tagOptions={tagOptions}
                        categoryOptions={categoryOptions}
                      />
                      <span className="flex-1" />
                      <Button
                        className={icon}
                        id={`recipe-step-${id}-up`}
                        aria-label={t('recipe.moveUp', { n: i + 1 })}
                        isDisabled={i === 0}
                        onPress={() => move(i, -1)}
                      >
                        <ArrowUp aria-hidden="true" size={14} />
                      </Button>
                      <Button
                        className={icon}
                        id={`recipe-step-${id}-down`}
                        aria-label={t('recipe.moveDown', { n: i + 1 })}
                        isDisabled={i === steps.length - 1}
                        onPress={() => move(i, 1)}
                      >
                        <ArrowDown aria-hidden="true" size={14} />
                      </Button>
                      <Button
                        className={icon}
                        id={`recipe-step-${id}-remove`}
                        aria-label={t('recipe.remove', { n: i + 1 })}
                        onPress={() => remove(i)}
                      >
                        <Trash2 aria-hidden="true" size={14} />
                      </Button>
                    </li>
                  ))}
                </ol>
              )}
              <div className="flex flex-wrap items-end gap-2">
                <Pick
                  label={t('recipe.newStep')}
                  value={adding}
                  options={OPS.map((o) => ({ id: o, label: t(`recipe.ops.${o}`) }))}
                  onChange={(v) => setAdding(v as Op)}
                />
                <Button
                  id="recipe-add"
                  className={btn}
                  isDisabled={steps.length >= 32}
                  onPress={() => change([...items, { id: nextId.current++, step: newStep(adding) }])}
                >
                  <Plus aria-hidden="true" size={14} />
                  {t('recipe.add')}
                </Button>
              </div>
              {error && (
                <p role="alert" className="text-danger">
                  {error}
                </p>
              )}
              <p role="status" className="sr-only">
                {preview ? summary(preview) : ''}
              </p>
              {preview && <Preview preview={preview} />}
            </>
          )}
          <div className="flex justify-end gap-2">
            <Button slot="close" className={btn}>
              {t('common.cancel')}
            </Button>
            <Button onPress={runPreview} isDisabled={!ready} isPending={busy} className={btn}>
              {busy ? t('app.loading') : t('edit.preview.button')}
            </Button>
            <Button
              onPress={apply}
              isDisabled={preview === null || preview.changes === 0}
              className={primary}
            >
              {preview && preview.tracks > 0
                ? t('recipe.applyTo', {
                    count: preview.tracks,
                    formatted: formatCount(preview.tracks, locale),
                  })
                : t('edit.apply')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );

  function summary(p: RecipePreview): string {
    return p.changes === 0
      ? t('edit.preview.none')
      : t('recipe.summary', {
          count: p.tracks,
          formatted: formatCount(p.tracks, locale),
          changes: t('edit.preview.changes', { count: p.changes, formatted: formatCount(p.changes, locale) }),
        });
  }
}

type Opt = { id: string; label: string };

function StepFields({
  step,
  n,
  patch,
  fieldOptions,
  tagOptions,
  categoryOptions,
}: {
  step: RecipeStep;
  n: number;
  patch: (p: Partial<RecipeStep>) => void;
  fieldOptions: (list: RecipeField[]) => Opt[];
  tagOptions: Opt[];
  categoryOptions: Opt[];
}) {
  const { t } = useTranslation();
  const f = (key: string, value: RecipeField, list: RecipeField[], name: string) => (
    <Pick
      label={t(`recipe.labels.${name}`, { n })}
      value={value}
      options={fieldOptions(list)}
      onChange={(v) => patch({ [key]: v } as Partial<RecipeStep>)}
    />
  );
  const text = (key: string, value: string, name: string) => (
    <TextField
      value={value}
      onChange={(v) => patch({ [key]: v } as Partial<RecipeStep>)}
      className="flex flex-col gap-0.5"
    >
      <Label className="text-fg-muted text-xs">{t(`recipe.labels.${name}`, { n })}</Label>
      <Input className={`${input} w-40`} />
    </TextField>
  );
  switch (step.op) {
    case 'copy':
    case 'move':
      return (
        <>
          {f('from', step.from, ALL, 'from')}
          {f('to', step.to, TEXT, 'to')}
        </>
      );
    case 'merge':
      return (
        <>
          {f('from', step.from, ALL, 'from')}
          {f('to', step.to, TEXT, 'to')}
          {text('separator', step.separator, 'separator')}
        </>
      );
    case 'swap':
      return (
        <>
          {f('a', step.a, TEXT, 'a')}
          {f('b', step.b, TEXT, 'b')}
        </>
      );
    case 'split':
      return (
        <>
          {f('field', step.field, TEXT, 'field')}
          {text('separator', step.separator, 'separator')}
          {f('into', step.into, TEXT, 'into')}
        </>
      );
    case 'prefix':
    case 'suffix':
      return (
        <>
          {f('field', step.field, TEXT, 'field')}
          {text('text', step.text, 'text')}
        </>
      );
    case 'case':
      return (
        <>
          {f('field', step.field, TEXT, 'field')}
          <Pick
            label={t('recipe.labels.mode', { n })}
            value={step.mode}
            options={CASES.map((c) => ({ id: c, label: t(`recipe.cases.${c}`) }))}
            onChange={(v) => patch({ mode: v as CaseMode })}
          />
        </>
      );
    case 'text':
      return (
        <>
          {f('field', step.field, TEXT, 'field')}
          <Pick
            label={t('recipe.labels.preset', { n })}
            value={step.preset}
            options={PRESETS.map((p) => ({ id: p, label: t(`recipe.presets.${p}`) }))}
            onChange={(v) => patch({ preset: v as TextPreset })}
          />
        </>
      );
    case 'number':
      return (
        <>
          {f('field', step.field, NUMBER, 'field')}
          <TextField
            value={step.delta === null ? '' : String(step.delta)}
            onChange={(v) => {
              const n = Number(v.replace(',', '.'));
              patch({ delta: v.trim() === '' || Number.isNaN(n) ? null : n });
            }}
            inputMode="decimal"
            className="flex flex-col gap-0.5"
          >
            <Label className="text-fg-muted text-xs">{t('recipe.labels.delta', { n })}</Label>
            <Input className={`${input} w-24`} />
          </TextField>
        </>
      );
    case 'hashtagTags':
      return (
        <>
          {f('field', step.field, TEXT, 'field')}
          {text('category', step.category, 'category')}
        </>
      );
    case 'replaceTag':
      return tagOptions.length === 0 ? (
        <span className="min-h-8 self-center text-fg-muted">{t('recipe.noTags')}</span>
      ) : (
        <>
          <Pick
            label={t('recipe.labels.fromTag', { n })}
            value={step.from ? String(step.from) : null}
            options={tagOptions}
            onChange={(v) => patch({ from: Number(v) })}
          />
          <Pick
            label={t('recipe.labels.toTag', { n })}
            value={step.to ? String(step.to) : null}
            options={tagOptions}
            onChange={(v) => patch({ to: Number(v) })}
          />
        </>
      );
    case 'clearTags':
      return (
        <Pick
          label={t('recipe.labels.category', { n })}
          value={step.category ? String(step.category) : 'all'}
          options={categoryOptions}
          onChange={(v) => patch({ category: v === 'all' ? null : Number(v) })}
        />
      );
    case 'markIncoming':
      return (
        <Pick
          label={t('recipe.labels.incoming', { n })}
          value={step.on ? 'on' : 'off'}
          options={[
            { id: 'on', label: t('recipe.incomingOn') },
            { id: 'off', label: t('recipe.incomingOff') },
          ]}
          onChange={(v) => patch({ on: v === 'on' })}
        />
      );
    default:
      return null;
  }
}

/** Labelled RAC Select over plain options. */
function Pick({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string | null;
  options: Opt[];
  onChange: (id: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <Select
      selectedKey={value}
      onSelectionChange={(k) => k !== null && onChange(String(k))}
      placeholder={t('recipe.choose')}
      className="flex flex-col gap-0.5"
    >
      <Label className="text-fg-muted text-xs">{label}</Label>
      <Button className={`${btn} min-w-36 justify-between`}>
        <SelectValue className="truncate" />
        <ChevronDown aria-hidden="true" size={14} />
      </Button>
      <Popover className="max-h-72 min-w-(--trigger-width) overflow-auto rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg">
        <ListBox className="outline-none">
          {options.map((o) => (
            <ListBoxItem
              key={o.id}
              id={o.id}
              textValue={o.label}
              className="cursor-default rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg"
            >
              {o.label}
            </ListBoxItem>
          ))}
        </ListBox>
      </Popover>
    </Select>
  );
}

const COLUMN_LABEL: Record<string, string> = {
  ...FIELD_LABEL,
  incoming: 'recipe.fields.incoming',
  date_added: 'columns.added',
};

function Preview({ preview }: { preview: RecipePreview }) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const none = t('inspector.none');
  const show = (field: string, v: string | null) => {
    if (v === null) {
      return none;
    }
    if (field === 'date_added') {
      return formatDate(Number(v), locale);
    }
    if (field === 'incoming') {
      return t(v === '1' ? 'recipe.yes' : 'recipe.no');
    }
    return v;
  };
  const line = (c: RecipeChange) => {
    switch (c.kind) {
      case 'field':
        return (
          <>
            <p className="truncate text-fg-muted text-xs">
              {t('edit.preview.row', {
                title: c.title ?? none,
                field: t(COLUMN_LABEL[c.field] ?? 'recipe.fields.other'),
              })}
            </p>
            <p className="break-words">
              {t('edit.preview.change', { old: show(c.field, c.old), new: show(c.field, c.new) })}
            </p>
          </>
        );
      case 'tag':
        return (
          <p className="break-words">
            {t(c.added ? 'recipe.tagAdded' : 'recipe.tagRemoved', { tag: c.tag, title: c.title ?? none })}
          </p>
        );
      case 'playlist':
        return (
          <p className="break-words">
            {t('recipe.playlistRemoved', {
              count: c.removed,
              formatted: formatCount(c.removed, locale),
              name: c.name,
            })}
          </p>
        );
    }
  };
  return (
    <section aria-labelledby="recipe-preview" className="flex min-h-0 flex-col gap-2">
      <h3 id="recipe-preview" className="font-semibold">
        {preview.changes === 0
          ? t('edit.preview.none')
          : t('recipe.summary', {
              count: preview.tracks,
              formatted: formatCount(preview.tracks, locale),
              changes: t('edit.preview.changes', {
                count: preview.changes,
                formatted: formatCount(preview.changes, locale),
              }),
            })}
      </h3>
      {preview.sample.length > 0 && (
        <ul className="max-h-64 overflow-auto rounded-md border border-border">
          {preview.sample.map((c, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: preview lines are a fixed snapshot
            <li key={i} className="border-border border-b px-2 py-1 last:border-b-0">
              {line(c)}
            </li>
          ))}
        </ul>
      )}
      <LockedNote count={preview.lockedSkipped} />
      {preview.changes > preview.sample.length && (
        <p className="text-fg-muted text-xs">
          {t('edit.preview.more', {
            formatted: formatCount(preview.changes - preview.sample.length, locale),
          })}
        </p>
      )}
    </section>
  );
}

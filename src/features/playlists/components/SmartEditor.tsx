import { useQuery } from '@tanstack/react-query';
import { Check, ChevronDown, Plus, X } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import {
  Button,
  Checkbox,
  CheckboxGroup,
  Dialog,
  DialogTrigger,
  Heading,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  Modal,
  ModalOverlay,
  Popover,
  Radio,
  RadioGroup,
  Select,
  SelectValue,
  TextField,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import {
  commands,
  type Match,
  type SmartField,
  type SmartFieldInfo,
  type SmartNode,
  type SmartOp,
  type SmartRules,
  type TrackColumn,
} from '../../../bindings';
import { toApiError } from '../../../lib/api';
import { TRACK_COLORS } from '../../../lib/colors';
import { formatCount } from '../../../lib/format';
import { listPaths, useListAction, useLists } from '../api';
import { useListUi } from '../store';

const MAX_DEPTH = 7;
const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const iconBtn =
  'flex min-h-6 min-w-6 shrink-0 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
const input =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus';
const option =
  'flex cursor-default items-center gap-2 rounded px-2 py-1 outline-none data-[focused]:bg-selection data-[focused]:text-selection-fg data-[selected]:font-semibold';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

/** Columns a limit can order by. */
const LIMIT_BY: TrackColumn[] = [
  'play_count',
  'rating',
  'date_added',
  'last_played',
  'bpm',
  'energy',
  'year',
  'title',
];

type Rule = Extract<SmartNode, { kind: 'rule' }>;
type Group = Extract<SmartNode, { kind: 'group' }>;

/** How many values an operator takes: 0, 1, 2 (range) or many (tags / lists). */
function arity(op: SmartOp): 0 | 1 | 2 | 'many' {
  switch (op) {
    case 'is_empty':
    case 'is_not_empty':
    case 'this_week':
    case 'this_month':
    case 'this_year':
    case 'is_true':
    case 'is_false':
      return 0;
    case 'between':
      return 2;
    case 'has_any':
    case 'has_all':
    case 'has_none':
    case 'in':
    case 'not_in':
      return 'many';
    default:
      return 1;
  }
}

/** A small RAC Select. */
function Pick<K extends string>({
  label,
  value,
  options,
  onChange,
  className,
}: {
  label: string;
  value: K;
  options: { id: K; label: string }[];
  onChange: (value: K) => void;
  className?: string;
}) {
  return (
    <Select
      aria-label={label}
      selectedKey={value}
      onSelectionChange={(k) => k !== null && onChange(String(k) as K)}
      className={className ?? 'min-w-0'}
    >
      <Button className="flex min-h-8 w-full items-center justify-between gap-1 rounded-md border border-border-strong bg-bg px-2 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus">
        <SelectValue className="truncate" />
        <ChevronDown aria-hidden="true" size={14} className="shrink-0" />
      </Button>
      <Popover className="min-w-(--trigger-width) rounded-md border border-border-strong bg-surface-raised p-1 shadow-lg">
        <ListBox className="max-h-72 overflow-auto outline-none">
          {options.map((o) => (
            <ListBoxItem key={o.id} id={o.id} textValue={o.label} className={option}>
              {o.label}
            </ListBoxItem>
          ))}
        </ListBox>
      </Popover>
    </Select>
  );
}

interface Ctx {
  fields: SmartFieldInfo[];
  tags: { id: string; label: string }[];
  lists: { id: string; label: string }[];
}

/**
 * Smartlist editor (PL-02/06/08): rules in nested all/any groups, a "top N" limit, and a live
 * count of matching tracks. Creates the smartlist on save when `id` is null.
 */
export function SmartEditor({
  id,
  name: initialName,
  parent,
  rules: initial,
}: {
  id: number | null;
  name: string;
  parent: number | null;
  rules: SmartRules;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? 'en';
  const close = useListUi((s) => s.close);
  const action = useListAction();
  const [name, setName] = useState(initialName);
  const [rules, setRules] = useState<SmartRules>(initial);
  const [count, setCount] = useState<number | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const fields = useQuery({
    queryKey: ['smartFields'],
    queryFn: () => commands.smartFields(),
    staleTime: Infinity,
  });
  const tags = useQuery({ queryKey: ['tags'], queryFn: () => commands.tagsList() });
  const lists = useLists();

  const ctx: Ctx = useMemo(() => {
    const flat = lists.data ?? [];
    const paths = listPaths(flat);
    return {
      fields: fields.data ?? [],
      tags: (tags.data ?? []).flatMap((c) =>
        c.tags.map((g) => ({ id: String(g.id), label: t('tags.chip', { category: c.name, name: g.name }) })),
      ),
      lists: flat
        .filter((n) => n.id !== null && n.id !== id)
        .map((n) => ({ id: String(n.id), label: paths.get(n.id ?? 0) ?? n.name })),
    };
  }, [fields.data, tags.data, lists.data, id, t]);

  // Live count, debounced: rules are checked in Rust (values, references, cycles).
  useEffect(() => {
    const timer = setTimeout(() => {
      commands.smartCount(id, rules).then(
        (n) => {
          setCount(n);
          setProblem(null);
        },
        (e) => {
          setCount(null);
          const err = toApiError(e);
          setProblem(err.code === 'invalid_input' ? t('smart.incomplete') : t(`errors.${err.code}`));
        },
      );
    }, 300);
    return () => clearTimeout(timer);
  }, [id, rules, t]);

  const save = async () => {
    const trimmed = name.trim();
    const saved = await action(
      // One command = one undo step (create/rename + rules together).
      () => commands.listSaveSmart(id, parent, trimmed, rules),
      t('smart.saved', { name: trimmed }),
    );
    if (typeof saved === 'number') {
      close();
      useUi.getState().setList(saved);
    }
  };

  const limit = rules.limit ?? null;
  return (
    <ModalOverlay
      isOpen
      onOpenChange={(o) => !o && close()}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal className="max-h-full w-full max-w-4xl overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl">
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {t(id === null ? 'smart.newTitle' : 'smart.editTitle')}
          </Heading>
          <TextField autoFocus value={name} onChange={setName} className="flex flex-col gap-1">
            <Label className="font-semibold">{t('lists.name')}</Label>
            <Input className={input} />
          </TextField>
          <MatchPicker value={rules.match} onChange={(match) => setRules({ ...rules, match })} />
          <NodesEditor
            nodes={rules.rules}
            depth={0}
            ctx={ctx}
            onChange={(next) => setRules({ ...rules, rules: next })}
          />
          <fieldset className="m-0 flex flex-wrap items-end gap-2 rounded-md border border-border p-2">
            <legend className="px-1 font-semibold">{t('smart.limit')}</legend>
            <Checkbox
              isSelected={limit !== null}
              onChange={(on) =>
                setRules({ ...rules, limit: on ? { count: 50, by: 'play_count', descending: true } : null })
              }
              className="group flex items-center gap-2"
            >
              <span className={box}>
                <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
              </span>
              {t('smart.limitOn')}
            </Checkbox>
            {limit && (
              <>
                <TextField
                  aria-label={t('smart.limitCount')}
                  value={String(limit.count)}
                  onChange={(v) => {
                    const n = Number.parseInt(v, 10);
                    setRules({ ...rules, limit: { ...limit, count: Number.isFinite(n) ? n : 0 } });
                  }}
                  inputMode="numeric"
                  className="w-24"
                >
                  <Input className={input} />
                </TextField>
                <span>{t('smart.limitBy')}</span>
                <Pick
                  label={t('smart.limitBy')}
                  value={limit.by}
                  options={LIMIT_BY.map((c) => ({ id: c, label: t(`smart.limitColumns.${c}`) }))}
                  onChange={(by) => setRules({ ...rules, limit: { ...limit, by } })}
                  className="w-44"
                />
                <Pick
                  label={t('smart.limitOrder')}
                  value={limit.descending ? 'desc' : 'asc'}
                  options={[
                    { id: 'desc', label: t('smart.highest') },
                    { id: 'asc', label: t('smart.lowest') },
                  ]}
                  onChange={(d) => setRules({ ...rules, limit: { ...limit, descending: d === 'desc' } })}
                  className="w-40"
                />
              </>
            )}
          </fieldset>
          {/* Polite: an incomplete rule right after "Add rule" is normal, not an alarm. */}
          <div role="status" className="min-h-5">
            {problem !== null ? (
              <p className="text-danger">{problem}</p>
            ) : (
              count !== null && <p>{t('smart.matches', { count, formatted: formatCount(count, locale) })}</p>
            )}
          </div>
          <div className="flex justify-end gap-2">
            <Button slot="close" className={btn}>
              {t('common.cancel')}
            </Button>
            <Button
              onPress={() => void save()}
              isDisabled={name.trim() === '' || problem !== null}
              className="min-h-8 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50"
            >
              {t('smart.save')}
            </Button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

function MatchPicker({ value, onChange }: { value: Match; onChange: (m: Match) => void }) {
  const { t } = useTranslation();
  return (
    <RadioGroup
      value={value}
      onChange={(v) => onChange(v as Match)}
      orientation="horizontal"
      className="flex items-center gap-3"
    >
      <Label>{t('smart.matchLabel')}</Label>
      {(['all', 'any'] as const).map((m) => (
        <Radio
          key={m}
          value={m}
          className="group flex items-center gap-1.5 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
        >
          <span className="h-4 w-4 rounded-full border border-border-strong group-data-[selected]:border-4 group-data-[selected]:border-accent" />
          {t(`smart.match.${m}`)}
        </Radio>
      ))}
    </RadioGroup>
  );
}

function NodesEditor({
  nodes,
  depth,
  ctx,
  onChange,
}: {
  nodes: SmartNode[];
  depth: number;
  ctx: Ctx;
  onChange: (nodes: SmartNode[]) => void;
}) {
  const { t } = useTranslation();
  const set = (i: number, node: SmartNode) => onChange(nodes.map((n, j) => (j === i ? node : n)));
  const remove = (i: number) => onChange(nodes.filter((_, j) => j !== i));
  const first = ctx.fields[0];
  const newRule = (): Rule => ({
    kind: 'rule',
    field: first?.field ?? 'title',
    op: first?.ops[0] ?? 'contains',
    values: [],
  });
  return (
    <div className="flex flex-col gap-2">
      {nodes.length === 0 && <p className="text-fg-muted">{t('smart.noRules')}</p>}
      {nodes.map((node, i) =>
        node.kind === 'group' ? (
          <GroupBox
            // biome-ignore lint/suspicious/noArrayIndexKey: rules have no identity besides their place
            key={i}
            group={node as Group}
            depth={depth + 1}
            ctx={ctx}
            onChange={(g) => set(i, g)}
            onRemove={() => remove(i)}
          />
        ) : (
          <RuleRow
            // biome-ignore lint/suspicious/noArrayIndexKey: rules have no identity besides their place
            key={i}
            rule={node as Rule}
            ctx={ctx}
            onChange={(r) => set(i, r)}
            onRemove={() => remove(i)}
          />
        ),
      )}
      <div className="flex gap-2">
        <Button onPress={() => onChange([...nodes, newRule()])} className={btn}>
          <Plus aria-hidden="true" size={14} />
          {t('smart.addRule')}
        </Button>
        {depth < MAX_DEPTH && (
          <Button
            onPress={() => onChange([...nodes, { kind: 'group', match: 'any', rules: [newRule()] }])}
            className={btn}
          >
            <Plus aria-hidden="true" size={14} />
            {t('smart.addGroup')}
          </Button>
        )}
      </div>
    </div>
  );
}

function GroupBox({
  group,
  depth,
  ctx,
  onChange,
  onRemove,
}: {
  group: Group;
  depth: number;
  ctx: Ctx;
  onChange: (g: Group) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  return (
    <fieldset className="m-0 flex flex-col gap-2 rounded-md border border-border-strong p-2">
      <legend className="sr-only">{t('smart.group')}</legend>
      <div className="flex items-center gap-2">
        <MatchPicker value={group.match} onChange={(match) => onChange({ ...group, match })} />
        <span className="flex-1" />
        <Button aria-label={t('smart.removeGroup')} onPress={onRemove} className={iconBtn}>
          <X aria-hidden="true" size={14} />
        </Button>
      </div>
      <NodesEditor
        nodes={group.rules}
        depth={depth}
        ctx={ctx}
        onChange={(rules) => onChange({ ...group, rules })}
      />
    </fieldset>
  );
}

function RuleRow({
  rule,
  ctx,
  onChange,
  onRemove,
}: {
  rule: Rule;
  ctx: Ctx;
  onChange: (r: Rule) => void;
  onRemove: () => void;
}) {
  const { t } = useTranslation();
  const info = ctx.fields.find((f) => f.field === rule.field);
  const ops = info?.ops ?? [];
  const values = rule.values ?? [];
  const n = arity(rule.op);
  const setValue = (i: number, v: string) => {
    const next = [...values];
    next[i] = v;
    onChange({ ...rule, values: next });
  };
  let value: ReactNode = null;
  if (info?.kind === 'color' && n === 1) {
    value = (
      <Pick
        label={t('smart.value')}
        value={values[0] ?? ''}
        options={[
          { id: '', label: t('smart.choose') },
          ...TRACK_COLORS.map((c) => ({ id: c as string, label: t(`colors.${c}`) })),
        ]}
        onChange={(v) => onChange({ ...rule, values: v === '' ? [] : [v] })}
        className="w-40"
      />
    );
  } else if (n === 'many') {
    value = (
      <MultiPick
        label={t('smart.valuesFor', { field: t(`smart.fields.${rule.field}`) })}
        options={info?.kind === 'tag' ? ctx.tags : ctx.lists}
        selected={values}
        onChange={(v) => onChange({ ...rule, values: v })}
      />
    );
  } else if (n === 1 || n === 2) {
    const placeholder = t(`smart.placeholder.${info?.kind ?? 'text'}`, { defaultValue: '' });
    value = (
      <div className="flex items-center gap-1.5">
        <TextField
          aria-label={t(n === 2 ? 'smart.from' : 'smart.value')}
          value={values[0] ?? ''}
          onChange={(v) => setValue(0, v)}
          className="w-40"
        >
          <Input placeholder={placeholder} className={input} />
        </TextField>
        {n === 2 && (
          <>
            <span>{t('smart.and')}</span>
            <TextField
              aria-label={t('smart.to')}
              value={values[1] ?? ''}
              onChange={(v) => setValue(1, v)}
              className="w-40"
            >
              <Input placeholder={placeholder} className={input} />
            </TextField>
          </>
        )}
        {info?.kind === 'date' && <span>{t('smart.days')}</span>}
      </div>
    );
  }
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Pick
        label={t('smart.field')}
        value={rule.field}
        options={ctx.fields.map((f) => ({ id: f.field, label: t(`smart.fields.${f.field}`) }))}
        onChange={(field: SmartField) => {
          const nextInfo = ctx.fields.find((f) => f.field === field);
          const keepOp = nextInfo?.ops.includes(rule.op);
          onChange({
            kind: 'rule',
            field,
            op: keepOp ? rule.op : (nextInfo?.ops[0] ?? rule.op),
            values: nextInfo?.kind === info?.kind ? values : [],
          });
        }}
        className="w-44"
      />
      <Pick
        label={t('smart.operator')}
        value={rule.op}
        options={ops.map((o) => ({ id: o, label: t(`smart.ops.${o}`) }))}
        onChange={(op: SmartOp) => onChange({ ...rule, op, values: arity(op) === 0 ? [] : values })}
        className="w-48"
      />
      {value}
      <span className="flex-1" />
      <Button
        aria-label={t('smart.removeRuleNamed', { field: t(`smart.fields.${rule.field}`) })}
        onPress={onRemove}
        className={iconBtn}
      >
        <X aria-hidden="true" size={14} />
      </Button>
    </div>
  );
}

/** Pick several tags or lists from a popover of checkboxes. */
function MultiPick({
  label,
  options,
  selected,
  onChange,
}: {
  label: string;
  options: { id: string; label: string }[];
  selected: string[];
  onChange: (v: string[]) => void;
}) {
  const { t } = useTranslation();
  const labels = options.filter((o) => selected.includes(o.id)).map((o) => o.label);
  return (
    <DialogTrigger>
      <Button
        aria-label={`${label}: ${labels.length > 0 ? labels.join(', ') : t('smart.choose')}`}
        className="flex min-h-8 max-w-72 items-center gap-1 rounded-md border border-border-strong bg-bg px-2 outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
      >
        <span className="truncate">{labels.length > 0 ? labels.join(', ') : t('smart.choose')}</span>
        <ChevronDown aria-hidden="true" size={14} className="shrink-0" />
      </Button>
      <Popover className="max-h-80 w-72 overflow-auto rounded-md border border-border-strong bg-surface-raised p-2 shadow-lg">
        <Dialog aria-label={t('smart.choose')} className="outline-none">
          {options.length === 0 ? (
            <p className="text-fg-muted">{t('smart.nothingToChoose')}</p>
          ) : (
            <CheckboxGroup
              aria-label={t('smart.choose')}
              value={selected}
              onChange={onChange}
              className="flex flex-col gap-1"
            >
              {options.map((o) => (
                <Checkbox key={o.id} value={o.id} className="group flex items-center gap-2">
                  <span className={box}>
                    <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
                  </span>
                  <span className="truncate">{o.label}</span>
                </Checkbox>
              ))}
            </CheckboxGroup>
          )}
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}

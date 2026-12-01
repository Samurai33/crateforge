import { Check, ChevronDown } from 'lucide-react';
import { type ComponentProps, type ReactNode, useEffect, useRef } from 'react';
import {
  Button,
  Checkbox,
  Dialog,
  Heading,
  Label,
  ListBox,
  ListBoxItem,
  Modal,
  ModalOverlay,
  Popover,
  ProgressBar,
  Select,
  SelectValue,
} from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import type { JobInfo } from '../../bindings';
import { ariaShortcut, formatShortcut, isModKey } from '../../lib/shortcuts';

export const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50 aria-disabled:opacity-50';
export const primary =
  'flex min-h-8 items-center gap-2 rounded-md bg-accent px-3 font-semibold text-accent-contrast outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 data-[disabled]:opacity-50 aria-disabled:opacity-50';
/** Destructive primary action: outlined in the danger token, never filled like a safe default. */
export const danger =
  'flex min-h-8 items-center gap-2 rounded-md border-2 border-danger bg-surface px-3 font-semibold text-danger outline-none data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[focus-visible]:outline-offset-2 aria-disabled:opacity-50';
export const field =
  'min-h-8 w-full min-w-0 rounded-md border border-border-strong bg-bg px-2 outline-none focus:outline-2 focus:outline-focus';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

/** Modal shell used by every sync dialog. */
export function Shell({
  open,
  onClose,
  title,
  wide,
  children,
}: {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  wide?: boolean;
  children: ReactNode;
}) {
  return (
    <ModalOverlay
      isOpen={open}
      onOpenChange={(o) => !o && onClose()}
      isDismissable
      className="fixed inset-0 z-50 flex items-center justify-center bg-scrim p-6"
    >
      <Modal
        className={`max-h-full w-full overflow-y-auto rounded-lg border border-border-strong bg-surface-raised shadow-xl ${wide ? 'max-w-3xl' : 'max-w-xl'}`}
      >
        <Dialog className="flex flex-col gap-3 p-4 outline-none">
          <Heading slot="title" className="font-semibold text-base">
            {title}
          </Heading>
          {children}
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

/** The primary button's visible shortcut hint (Mod+Enter). */
export function PrimaryLabel({ children, danger: isDanger }: { children: ReactNode; danger?: boolean }) {
  return (
    <>
      {children}
      <span
        aria-hidden="true"
        className={`rounded border px-1 font-normal text-xs ${isDanger ? 'border-current' : 'border-accent-contrast/50'}`}
      >
        {formatShortcut('mod+enter')}
      </span>
    </>
  );
}

/** Mod+Enter runs the dialog's primary action when it is available (the dialog is modal). */
export function useModEnter(run: () => void, enabled: boolean): void {
  const latest = useRef({ run, enabled });
  useEffect(() => {
    latest.current = { run, enabled };
  });
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Enter' && isModKey(e) && !e.defaultPrevented && !e.repeat && latest.current.enabled) {
        e.preventDefault();
        latest.current.run();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}

/**
 * Button that is "disabled" with aria-disabled instead of `isDisabled`: a disabled RAC Button
 * drops focus, which strands keyboard users when the pressed button disables itself (WCAG 2.4.3).
 */
export function GuardButton({
  disabled,
  onPress,
  ...rest
}: Omit<ComponentProps<typeof Button>, 'isDisabled' | 'onPress'> & {
  disabled: boolean;
  onPress: () => void;
}) {
  return (
    <Button
      {...rest}
      aria-disabled={disabled}
      onPress={() => {
        if (!disabled) {
          onPress();
        }
      }}
    />
  );
}

/** The primary action's `aria-keyshortcuts` value (Mod+Enter). */
export const MOD_ENTER = ariaShortcut('mod+enter');

/** Progress bar for a running job: accessible name, `done of total`, and the job's current step. */
export function JobProgress({ job, label }: { job: JobInfo | null; label: string }) {
  const { t, i18n } = useTranslation();
  const total = job?.total ?? 0;
  const done = Math.min(job?.done ?? 0, total);
  const fmt = new Intl.NumberFormat(i18n.resolvedLanguage ?? 'en');
  const counts = t('sync.progressValue', { done: fmt.format(done), total: fmt.format(total) });
  const step = job?.message ? t(job.message, { defaultValue: job.message }) : '';
  return (
    <ProgressBar
      aria-label={label}
      value={done}
      maxValue={Math.max(total, 1)}
      isIndeterminate={total <= 0}
      {...(total > 0 ? { valueLabel: counts } : {})}
      className="flex flex-col gap-1"
    >
      {({ percentage }) => (
        <>
          <div className="h-2 w-full overflow-hidden rounded-full bg-border">
            <div className="h-full bg-accent" style={{ width: `${total > 0 ? (percentage ?? 0) : 0}%` }} />
          </div>
          <div className="flex justify-between gap-2 text-fg-muted text-xs">
            <span className="min-w-0 truncate">{step}</span>
            {total > 0 && <span className="tabular-nums">{counts}</span>}
          </div>
        </>
      )}
    </ProgressBar>
  );
}

export function Tick({
  selected,
  onChange,
  disabled,
  children,
}: {
  selected: boolean;
  onChange: (v: boolean) => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <Checkbox
      isSelected={selected}
      onChange={onChange}
      isDisabled={disabled ?? false}
      className="group flex min-h-6 items-center gap-2 data-[disabled]:opacity-50"
    >
      <span className={box}>
        <Check aria-hidden="true" size={12} className="invisible group-data-[selected]:visible" />
      </span>
      {children}
    </Checkbox>
  );
}

export interface Opt<T extends string = string> {
  id: T;
  label: string;
}

/** Labelled RAC Select over plain options. */
export function Pick<T extends string>({
  label,
  value,
  options,
  onChange,
  autoFocus,
}: {
  label: string;
  value: T;
  options: Opt<T>[];
  onChange: (id: T) => void;
  autoFocus?: boolean;
}) {
  const { t } = useTranslation();
  return (
    <Select
      selectedKey={value}
      onSelectionChange={(k) => {
        const hit = options.find((o) => o.id === k);
        if (hit) {
          onChange(hit.id);
        }
      }}
      placeholder={t('recipe.choose')}
      className="flex flex-col gap-0.5"
    >
      <Label className="text-fg-muted text-xs">{label}</Label>
      <Button autoFocus={autoFocus ?? false} className={`${btn} min-w-48 justify-between`}>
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

/** Label/value rows (SAFE-09 source and target facts). */
export function Facts({ rows }: { rows: [label: string, value: ReactNode][] }) {
  return (
    <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1">
      {rows.map(([k, v]) => (
        <div key={k} className="contents">
          <dt className="text-fg-muted">{k}</dt>
          <dd className="min-w-0 break-words tabular-nums">{v}</dd>
        </div>
      ))}
    </dl>
  );
}

export function formatDateTime(ms: number | null, locale: string): string {
  return ms === null
    ? ''
    : new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(ms);
}

export function formatBytes(n: number, locale: string): string {
  const mb = n / (1024 * 1024);
  const f = (v: number, unit: string) =>
    `${new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(v)} ${unit}`;
  return mb >= 1 ? f(mb, 'MB') : f(n / 1024, 'KB');
}

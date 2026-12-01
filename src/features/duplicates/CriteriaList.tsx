import { ArrowDown, ArrowUp } from 'lucide-react';
import { useRef } from 'react';
import { Button } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import type { Criterion } from '../../bindings';
import { DEFAULT_CRITERIA } from './options';

const iconBtn =
  'flex h-6 w-6 items-center justify-center rounded-md border border-border-strong outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';
const btn =
  'flex min-h-8 items-center gap-1.5 rounded-md border border-border-strong px-3 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus data-[disabled]:opacity-50';

/**
 * Keeper criteria (DD-03): the first one that differs between two copies decides which is kept.
 * Reordered with buttons (keyboard-friendly); focus follows the moved row's button.
 */
export function CriteriaList({
  criteria,
  onChange,
  announce,
}: {
  criteria: Criterion[];
  onChange: (criteria: Criterion[]) => void;
  announce: (text: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const listRef = useRef<HTMLOListElement>(null);
  const move = (index: number, by: -1 | 1) => {
    const to = index + by;
    const item = criteria[index];
    if (item === undefined || to < 0 || to >= criteria.length) {
      return;
    }
    const next = [...criteria];
    next.splice(index, 1);
    next.splice(to, 0, item);
    onChange(next);
    announce(
      t('dupes.criteria.moved', {
        criterion: t(`dupes.criterion.${item}`),
        position: to + 1,
        total: criteria.length,
      }),
    );
    const dir = by === -1 ? 'up' : 'down';
    // At the top/bottom the pressed button becomes disabled: focus its twin instead.
    requestAnimationFrame(() => {
      const find = (d: string) =>
        listRef.current?.querySelector<HTMLButtonElement>(`[data-crit="${item}"][data-dir="${d}"]`);
      const first = find(dir);
      (first && !first.disabled ? first : find(dir === 'up' ? 'down' : 'up'))?.focus();
    });
  };
  const isDefault = criteria.every((c, i) => c === DEFAULT_CRITERIA[i]);
  return (
    <details className="border-border border-t px-3 py-2">
      <summary className="min-h-6 cursor-default rounded-sm font-semibold outline-none focus-visible:outline-2 focus-visible:outline-focus">
        {t('dupes.criteria.title')}
      </summary>
      <p className="py-1 text-fg-muted text-xs">{t('dupes.criteria.hint')}</p>
      <ol ref={listRef} className="flex flex-col gap-1">
        {criteria.map((c, i) => (
          <li key={c} className="flex items-center gap-2">
            <span className="w-6 text-right text-fg-muted tabular-nums">
              {t('dupes.criteria.position', {
                n: new Intl.NumberFormat(i18n.resolvedLanguage ?? 'en').format(i + 1),
              })}
            </span>
            <span className="min-w-0 flex-1">{t(`dupes.criterion.${c}`)}</span>
            <Button
              className={iconBtn}
              data-crit={c}
              data-dir="up"
              isDisabled={i === 0}
              aria-label={t('dupes.criteria.up', { criterion: t(`dupes.criterion.${c}`) })}
              onPress={() => move(i, -1)}
            >
              <ArrowUp aria-hidden="true" size={14} />
            </Button>
            <Button
              className={iconBtn}
              data-crit={c}
              data-dir="down"
              isDisabled={i === criteria.length - 1}
              aria-label={t('dupes.criteria.down', { criterion: t(`dupes.criterion.${c}`) })}
              onPress={() => move(i, 1)}
            >
              <ArrowDown aria-hidden="true" size={14} />
            </Button>
          </li>
        ))}
      </ol>
      <Button className={`${btn} mt-2`} isDisabled={isDefault} onPress={() => onChange(DEFAULT_CRITERIA)}>
        {t('dupes.criteria.reset')}
      </Button>
    </details>
  );
}

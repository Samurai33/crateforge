import { ArrowDown, ArrowUp, Check, Columns3, Minus, Plus } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { Button, Checkbox, Dialog, DialogTrigger, Heading, Popover } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { type LibraryColumn, resolvedLayout } from '../columns';

const iconBtn =
  'flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[disabled]:opacity-40 data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

const MIN_WIDTH = 40;
const MAX_WIDTH = 1000;
const WIDTH_STEP = 16;

/**
 * Column chooser (LIB-02): show/hide each column, move it up/down (the keyboard path for
 * reordering) and make it narrower/wider (the single-pointer alternative to dragging a header
 * edge, 2.5.7). Changes are announced inside the popover, which hides the rest of the app.
 */
export function ColumnsMenu({ catalog }: { catalog: LibraryColumn[] }) {
  const { t } = useTranslation();
  const columns = useUi((s) => s.columns);
  const setColumns = useUi((s) => s.setColumns);
  const { order, hidden } = resolvedLayout(catalog, columns);
  const byId = new Map(catalog.map((c) => [c.id, c]));
  const widths = new Map(columns.widths);
  const idPrefix = useId();
  const [announce, setAnnounce] = useState('');
  /** Button to focus after a move: the moved row's arrow, or its other arrow at the list's end. */
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    if (refocus.current) {
      document.getElementById(refocus.current)?.focus();
      refocus.current = null;
    }
  });

  const save = (nextOrder: string[], nextHidden: Set<string>, nextWidths = columns.widths) =>
    setColumns({ order: nextOrder, hidden: [...nextHidden], widths: nextWidths });
  const move = (index: number, delta: -1 | 1) => {
    const next = [...order];
    const [id] = next.splice(index, 1);
    if (id !== undefined) {
      const to = index + delta;
      next.splice(to, 0, id);
      save(next, hidden);
      const atEnd = delta === -1 ? to === 0 : to === next.length - 1;
      refocus.current = `${idPrefix}-${id}-${(delta === -1) !== atEnd ? 'up' : 'down'}`;
      setAnnounce(
        t('columns.moved', { column: byId.get(id)?.header ?? '', position: to + 1, total: next.length }),
      );
    }
  };
  const resize = (id: string, delta: number) => {
    const current = widths.get(id) ?? byId.get(id)?.width ?? 100;
    const width = Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, current + delta));
    save(order, hidden, [...columns.widths.filter(([c]) => c !== id), [id, width]]);
    setAnnounce(t('columns.resized', { column: byId.get(id)?.header ?? '', width }));
  };

  return (
    <DialogTrigger>
      <Button className="flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus">
        <Columns3 aria-hidden="true" size={14} />
        {t('columns.choose')}
      </Button>
      <Popover className="max-h-[70vh] w-80 overflow-auto rounded-md border border-border-strong bg-surface-raised p-3 shadow-lg">
        <Dialog className="flex flex-col gap-2 outline-none">
          <Heading slot="title" className="font-semibold">
            {t('columns.choose')}
          </Heading>
          <ul className="flex flex-col gap-0.5">
            {order.map((id, i) => {
              const c = byId.get(id);
              if (!c) {
                return null;
              }
              return (
                <li key={id} className="flex items-center gap-1">
                  <Checkbox
                    isSelected={!hidden.has(id)}
                    isDisabled={id === 'title'}
                    onChange={(show) => {
                      const next = new Set(hidden);
                      if (show) {
                        next.delete(id);
                      } else {
                        next.add(id);
                      }
                      save(order, next);
                    }}
                    className="group flex min-w-0 flex-1 items-center gap-2 py-0.5 data-[disabled]:opacity-70"
                  >
                    <span className={box}>
                      <Check
                        aria-hidden="true"
                        size={12}
                        className="invisible group-data-[selected]:visible"
                      />
                    </span>
                    <span className="truncate">{c.header}</span>
                  </Checkbox>
                  <Button
                    id={`${idPrefix}-${id}-up`}
                    aria-label={t('columns.moveUp', { column: c.header })}
                    isDisabled={i === 0}
                    onPress={() => move(i, -1)}
                    className={iconBtn}
                  >
                    <ArrowUp aria-hidden="true" size={14} />
                  </Button>
                  <Button
                    id={`${idPrefix}-${id}-down`}
                    aria-label={t('columns.moveDown', { column: c.header })}
                    isDisabled={i === order.length - 1}
                    onPress={() => move(i, 1)}
                    className={iconBtn}
                  >
                    <ArrowDown aria-hidden="true" size={14} />
                  </Button>
                  <Button
                    aria-label={t('columns.narrower', { column: c.header })}
                    isDisabled={(widths.get(id) ?? c.width) <= MIN_WIDTH}
                    onPress={() => resize(id, -WIDTH_STEP)}
                    className={iconBtn}
                  >
                    <Minus aria-hidden="true" size={14} />
                  </Button>
                  <Button
                    aria-label={t('columns.wider', { column: c.header })}
                    isDisabled={(widths.get(id) ?? c.width) >= MAX_WIDTH}
                    onPress={() => resize(id, WIDTH_STEP)}
                    className={iconBtn}
                  >
                    <Plus aria-hidden="true" size={14} />
                  </Button>
                </li>
              );
            })}
          </ul>
          <p className="text-fg-muted text-xs">{t('columns.resizeHint')}</p>
          <p role="status" className="sr-only">
            {announce}
          </p>
          <Button
            onPress={() => setColumns({ order: [], hidden: [], widths: [] })}
            className="min-h-7 self-start rounded-md border border-border-strong px-2.5 outline-none data-[hovered]:bg-surface data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus"
          >
            {t('columns.reset')}
          </Button>
        </Dialog>
      </Popover>
    </DialogTrigger>
  );
}

import { ArrowDown, ArrowUp, Check, Columns3 } from 'lucide-react';
import { Button, Checkbox, Dialog, DialogTrigger, Heading, Popover } from 'react-aria-components';
import { useTranslation } from 'react-i18next';
import { useUi } from '../../../app/store';
import { type LibraryColumn, resolvedLayout } from '../columns';

const iconBtn =
  'flex min-h-6 min-w-6 items-center justify-center rounded text-fg-muted outline-none data-[hovered]:text-fg data-[disabled]:opacity-40 data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus';
const box =
  'flex h-4 w-4 shrink-0 items-center justify-center rounded-sm border border-border-strong group-data-[selected]:bg-accent group-data-[selected]:text-accent-contrast group-data-[focus-visible]:outline-2 group-data-[focus-visible]:outline-focus';

/**
 * Column chooser (LIB-02): show/hide each column and move it up/down — the keyboard path for
 * reordering. Widths change by dragging a header edge or Mod+←/→ in the header row.
 */
export function ColumnsMenu({ catalog }: { catalog: LibraryColumn[] }) {
  const { t } = useTranslation();
  const columns = useUi((s) => s.columns);
  const setColumns = useUi((s) => s.setColumns);
  const { order, hidden } = resolvedLayout(catalog, columns);
  const byId = new Map(catalog.map((c) => [c.id, c]));

  const save = (nextOrder: string[], nextHidden: Set<string>) =>
    setColumns({ order: nextOrder, hidden: [...nextHidden], widths: columns.widths });
  const move = (index: number, delta: -1 | 1) => {
    const next = [...order];
    const [id] = next.splice(index, 1);
    if (id !== undefined) {
      next.splice(index + delta, 0, id);
      save(next, hidden);
    }
  };

  return (
    <DialogTrigger>
      <Button className="flex min-h-7 items-center gap-1.5 rounded-md border border-border-strong bg-surface px-2.5 outline-none data-[hovered]:bg-surface-raised data-[focus-visible]:outline-2 data-[focus-visible]:outline-focus">
        <Columns3 aria-hidden="true" size={14} />
        {t('columns.choose')}
      </Button>
      <Popover className="max-h-[70vh] w-72 overflow-auto rounded-md border border-border-strong bg-surface-raised p-3 shadow-lg">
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
                    aria-label={t('columns.moveUp', { column: c.header })}
                    isDisabled={i === 0}
                    onPress={() => move(i, -1)}
                    className={iconBtn}
                  >
                    <ArrowUp aria-hidden="true" size={14} />
                  </Button>
                  <Button
                    aria-label={t('columns.moveDown', { column: c.header })}
                    isDisabled={i === order.length - 1}
                    onPress={() => move(i, 1)}
                    className={iconBtn}
                  >
                    <ArrowDown aria-hidden="true" size={14} />
                  </Button>
                </li>
              );
            })}
          </ul>
          <p className="text-fg-muted text-xs">{t('columns.resizeHint')}</p>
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

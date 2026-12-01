/* biome-ignore-all lint/a11y/useSemanticElements: virtualized rows are absolutely positioned, which <table> layout can't do; ARIA grid roles are the APG-sanctioned alternative (ADR-0004) */
/* biome-ignore-all lint/a11y/useFocusableInteractive: APG grid with aria-activedescendant — only the grid container is focusable; rows/cells are referenced, not focused */
import { useVirtualizer } from '@tanstack/react-virtual';
import { ArrowDown, ArrowUp } from 'lucide-react';
import {
  type KeyboardEvent,
  type MouseEvent,
  memo,
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from 'react';
import { isModKey } from '../../lib/shortcuts';

export interface GridColumn<R> {
  id: string;
  /** Already-translated header label. */
  header: string;
  width: number;
  align?: 'start' | 'end';
  sortable?: boolean;
  cell: (row: R) => ReactNode;
}

export interface GridSort {
  columnId: string;
  descending: boolean;
}

export interface GridProps<R> {
  /** Accessible name of the grid. */
  label: string;
  rowCount: number;
  columns: readonly GridColumn<R>[];
  /** Row at `index`, or `undefined` while its window is loading. */
  getRow: (index: number) => R | undefined;
  /** Called with the rendered index range so the data source can fetch windows. */
  onRangeChange: (start: number, end: number) => void;
  sort?: GridSort | undefined;
  onSortChange?: (sort: GridSort) => void;
  selection: ReadonlySet<number>;
  onSelectionChange: (selection: Set<number>, activeIndex: number) => void;
  /** The focused (active) row changed — e.g. Mod+arrow moves focus without selecting. */
  onActiveChange?: (index: number) => void;
  /** Enter / double click. */
  onActivate?: (index: number) => void;
  /** Shown instead of rows when `rowCount` is 0. */
  empty?: ReactNode;
  /** Text shown in loading rows (translated). */
  loadingLabel: string;
  rowHeight?: number;
}

const OVERSCAN = 8;

/**
 * Virtualized data grid implementing the WAI-ARIA APG grid pattern with a row focus model
 * (ADR-0004, UX.md §2): one tab stop, `aria-activedescendant`, arrows/PageUp/PageDown/Home/End,
 * Shift range, Mod toggle, Space, Mod+A, Enter. Only visible rows are in the DOM.
 */
export function Grid<R>({
  label,
  rowCount,
  columns,
  getRow,
  onRangeChange,
  sort,
  onSortChange,
  selection,
  onSelectionChange,
  onActiveChange,
  onActivate,
  empty,
  loadingLabel,
  rowHeight = 24,
}: GridProps<R>) {
  const idPrefix = useId();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);
  const anchor = useRef(0);
  /** Focus changes are only reported once the user has interacted with the grid. */
  const touched = useRef(false);
  const totalWidth = useMemo(() => columns.reduce((sum, c) => sum + c.width, 0), [columns]);

  const virtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: OVERSCAN,
  });
  const items = virtualizer.getVirtualItems();
  const first = items[0]?.index ?? 0;
  const last = items[items.length - 1]?.index ?? 0;

  useEffect(() => {
    if (rowCount > 0) {
      onRangeChange(first, last);
    }
  }, [first, last, rowCount, onRangeChange]);

  useEffect(() => {
    if (touched.current) {
      onActiveChange?.(active);
    }
  }, [active, onActiveChange]);

  // Keep the active row valid when the row set changes (new search/sort).
  useEffect(() => {
    if (active >= rowCount) {
      setActive(Math.max(0, rowCount - 1));
    }
  }, [active, rowCount]);

  const moveTo = useCallback(
    (index: number, mode: 'replace' | 'extend' | 'keep') => {
      if (rowCount === 0) {
        return;
      }
      const next = Math.max(0, Math.min(rowCount - 1, index));
      touched.current = true;
      setActive(next);
      virtualizer.scrollToIndex(next, { align: 'auto' });
      if (mode === 'replace') {
        anchor.current = next;
        onSelectionChange(new Set([next]), next);
      } else if (mode === 'extend') {
        const [a, b] = anchor.current < next ? [anchor.current, next] : [next, anchor.current];
        const range = new Set<number>();
        for (let i = a; i <= b; i++) {
          range.add(i);
        }
        onSelectionChange(range, next);
      }
    },
    [rowCount, virtualizer, onSelectionChange],
  );

  const onKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      const page = Math.max(
        1,
        Math.floor((scrollRef.current?.clientHeight ?? rowHeight * 10) / rowHeight) - 1,
      );
      const mode = e.shiftKey ? 'extend' : isModKey(e) ? 'keep' : 'replace';
      const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page };
      const step = steps[e.key];
      if (step !== undefined) {
        e.preventDefault();
        moveTo(active + step, mode);
      } else if (e.key === 'Home' || e.key === 'End') {
        e.preventDefault();
        moveTo(e.key === 'Home' ? 0 : rowCount - 1, mode);
      } else if (e.key === ' ') {
        e.preventDefault();
        const next = new Set(selection);
        if (next.has(active)) {
          next.delete(active);
        } else {
          next.add(active);
        }
        anchor.current = active;
        onSelectionChange(next, active);
      } else if (e.key === 'a' && isModKey(e)) {
        e.preventDefault();
        onSelectionChange(new Set(Array.from({ length: rowCount }, (_, i) => i)), active);
      } else if (e.key === 'Enter' && onActivate && rowCount > 0) {
        e.preventDefault();
        onActivate(active);
      }
    },
    [active, moveTo, onActivate, onSelectionChange, rowCount, rowHeight, selection],
  );

  const onRowMouseDown = useCallback(
    (index: number, e: MouseEvent) => {
      touched.current = true;
      if (e.shiftKey) {
        moveTo(index, 'extend');
      } else if (isModKey(e)) {
        const next = new Set(selection);
        if (next.has(index)) {
          next.delete(index);
        } else {
          next.add(index);
        }
        anchor.current = index;
        setActive(index);
        onSelectionChange(next, index);
      } else {
        moveTo(index, 'replace');
      }
      scrollRef.current?.focus({ preventScroll: true });
    },
    [moveTo, onSelectionChange, selection],
  );

  const rowId = (index: number) => `${idPrefix}-row-${index}`;

  return (
    <div
      ref={scrollRef}
      role="grid"
      aria-label={label}
      aria-rowcount={rowCount + 1}
      aria-colcount={columns.length}
      aria-multiselectable="true"
      aria-activedescendant={rowCount > 0 ? rowId(active) : undefined}
      tabIndex={0}
      onKeyDown={onKeyDown}
      className="cf-grid relative h-full overflow-auto bg-surface outline-none focus-visible:outline-2 focus-visible:outline-focus focus-visible:-outline-offset-2"
    >
      <div role="rowgroup" className="sticky top-0 z-10 bg-surface-raised" style={{ width: totalWidth }}>
        <div
          role="row"
          aria-rowindex={1}
          className="flex border-border border-b"
          style={{ height: rowHeight + 4 }}
        >
          {columns.map((col) => {
            const sorted = sort?.columnId === col.id;
            const ariaSort = sorted ? (sort.descending ? 'descending' : 'ascending') : 'none';
            return (
              <div
                key={col.id}
                role="columnheader"
                aria-sort={col.sortable ? ariaSort : undefined}
                className="flex shrink-0 items-center"
                style={{ width: col.width }}
              >
                {col.sortable && onSortChange ? (
                  <button
                    type="button"
                    tabIndex={-1}
                    onClick={() =>
                      onSortChange({ columnId: col.id, descending: sorted ? !sort.descending : false })
                    }
                    className={`flex h-full w-full items-center gap-1 px-2 font-semibold text-fg-muted hover:text-fg ${col.align === 'end' ? 'justify-end' : ''}`}
                  >
                    {col.header}
                    {sorted &&
                      (sort.descending ? (
                        <ArrowDown aria-hidden="true" size={12} />
                      ) : (
                        <ArrowUp aria-hidden="true" size={12} />
                      ))}
                  </button>
                ) : (
                  <span className="px-2 font-semibold text-fg-muted">{col.header}</span>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {rowCount === 0 ? (
        empty
      ) : (
        <div
          role="rowgroup"
          style={{ height: virtualizer.getTotalSize(), width: totalWidth, position: 'relative' }}
        >
          {items.map((item) => (
            <GridRow
              key={item.key}
              id={rowId(item.index)}
              index={item.index}
              top={item.start}
              height={rowHeight}
              row={getRow(item.index)}
              columns={columns}
              active={item.index === active}
              selected={selection.has(item.index)}
              loadingLabel={loadingLabel}
              onMouseDown={onRowMouseDown}
              onDoubleClick={onActivate}
            />
          ))}
        </div>
      )}
    </div>
  );
}

interface GridRowProps<R> {
  id: string;
  index: number;
  top: number;
  height: number;
  row: R | undefined;
  columns: readonly GridColumn<R>[];
  active: boolean;
  selected: boolean;
  loadingLabel: string;
  onMouseDown: (index: number, e: MouseEvent) => void;
  onDoubleClick: ((index: number) => void) | undefined;
}

function GridRowInner<R>({
  id,
  index,
  top,
  height,
  row,
  columns,
  active,
  selected,
  loadingLabel,
  onMouseDown,
  onDoubleClick,
}: GridRowProps<R>) {
  return (
    <div
      id={id}
      role="row"
      aria-rowindex={index + 2}
      aria-selected={selected}
      data-active={active || undefined}
      onMouseDown={(e) => onMouseDown(index, e)}
      onDoubleClick={() => onDoubleClick?.(index)}
      className="cf-grid-row absolute left-0 flex border-border/50 border-b data-[active]:outline-1 data-[active]:outline-focus data-[active]:-outline-offset-1 aria-selected:bg-selection aria-selected:text-selection-fg"
      style={{ transform: `translateY(${top}px)`, height }}
    >
      {row === undefined ? (
        <div role="gridcell" className="px-2 text-fg-muted" style={{ width: '100%' }}>
          {loadingLabel}
        </div>
      ) : (
        columns.map((col) => (
          <div
            key={col.id}
            role="gridcell"
            className={`shrink-0 truncate px-2 leading-6 ${col.align === 'end' ? 'text-right' : ''}`}
            style={{ width: col.width }}
          >
            {col.cell(row)}
          </div>
        ))
      )}
    </div>
  );
}

const GridRow = memo(GridRowInner) as typeof GridRowInner;

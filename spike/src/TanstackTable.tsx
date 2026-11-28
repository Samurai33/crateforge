import { useVirtualizer } from '@tanstack/react-virtual';
import { type KeyboardEvent, useCallback, useRef, useState } from 'react';
import { COLUMNS, type TrackRow } from './data';

interface Props {
  rows: TrackRow[];
  height: number;
}

const ROW_H = 24;
const TOTAL_W = COLUMNS.reduce((s, c) => s + c.width, 0);

/** Variant B: TanStack Virtual + hand-written APG grid semantics (row focus model). */
export function TanstackTable({ rows, height }: Props) {
  const parentRef = useRef<HTMLDivElement>(null);
  const [focused, setFocused] = useState(0);
  const virt = useVirtualizer({
    count: rows.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => ROW_H,
    overscan: 12,
  });

  const onKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      const page = Math.floor(height / ROW_H) - 1;
      const moves: Record<string, number> = {
        ArrowDown: 1,
        ArrowUp: -1,
        PageDown: page,
        PageUp: -page,
      };
      let next: number | undefined;
      const delta = moves[e.key];
      if (delta !== undefined) {
        next = focused + delta;
      } else if (e.key === 'Home' && e.ctrlKey) {
        next = 0;
      } else if (e.key === 'End' && e.ctrlKey) {
        next = rows.length - 1;
      }
      if (next === undefined) {
        return;
      }
      e.preventDefault();
      const clamped = Math.max(0, Math.min(rows.length - 1, next));
      setFocused(clamped);
      virt.scrollToIndex(clamped, { align: 'auto' });
    },
    [focused, height, rows.length, virt],
  );

  return (
    <div
      ref={parentRef}
      role="grid"
      aria-label="Tracks (TanStack)"
      aria-rowcount={rows.length + 1}
      aria-colcount={COLUMNS.length}
      aria-multiselectable="true"
      aria-activedescendant={`row-${focused}`}
      tabIndex={0}
      onKeyDown={onKeyDown}
      data-bench-scroller
      className="grid"
      style={{ height, overflow: 'auto' }}
    >
      <div role="rowgroup" className="thead" style={{ width: TOTAL_W }}>
        <div role="row" aria-rowindex={1} className="tr head">
          {COLUMNS.map((c) => (
            <div key={c.key} role="columnheader" className="th" style={{ width: c.width }}>
              {c.name}
            </div>
          ))}
        </div>
      </div>
      <div role="rowgroup" style={{ height: virt.getTotalSize(), width: TOTAL_W, position: 'relative' }}>
        {virt.getVirtualItems().map((v) => {
          const row = rows[v.index];
          if (row === undefined) {
            return null;
          }
          return (
            <div
              key={v.key}
              id={`row-${v.index}`}
              role="row"
              aria-rowindex={v.index + 2}
              aria-selected={v.index === focused}
              className={v.index === focused ? 'tr focused' : 'tr'}
              style={{ position: 'absolute', top: 0, transform: `translateY(${v.start}px)`, height: ROW_H }}
            >
              {COLUMNS.map((c) => (
                <div key={c.key} role="gridcell" className="td" style={{ width: c.width }}>
                  {row[c.key]}
                </div>
              ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}

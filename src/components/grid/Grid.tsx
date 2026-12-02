/* biome-ignore-all lint/a11y/useSemanticElements: virtualized rows are absolutely positioned, which <table> layout can't do; ARIA grid roles are the APG-sanctioned alternative (ADR-0004) */
/* biome-ignore-all lint/a11y/useFocusableInteractive: APG grid with aria-activedescendant — only the grid container is focusable; rows/cells are referenced, not focused */
import { defaultRangeExtractor, type Range, useVirtualizer } from '@tanstack/react-virtual';
import { ArrowDown, ArrowUp } from 'lucide-react';
import {
  type DragEvent,
  type KeyboardEvent,
  type MouseEvent,
  memo,
  type PointerEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import { isModKey, isPlainShortcutKey } from '../../lib/shortcuts';

/** Root font size in px; follows app zoom, which sets it on <html> (a style mutation, not a resize). */
function subscribeRootFont(notify: () => void): () => void {
  const observer = new MutationObserver(notify);
  observer.observe(document.documentElement, { attributes: true, attributeFilter: ['style'] });
  return () => observer.disconnect();
}
function rootFontPx(): number {
  return Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
}

export interface GridColumn<R> {
  id: string;
  /** Already-translated header label. */
  header: string;
  width: number;
  align?: 'start' | 'end';
  sortable?: boolean;
  cell: (row: R) => ReactNode;
  /** Editable in place (F2): the text to start editing from. */
  edit?: (row: R) => string;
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
  /** Primary sort first. */
  sort?: readonly GridSort[];
  onSortChange?: (sort: GridSort[]) => void;
  /** Most sort levels Shift+click can build. */
  maxSorts?: number;
  /** Shift+click tried to add a level beyond `maxSorts` (announce it). */
  onSortLimit?: (maxSorts: number) => void;
  /** Description of a header that holds a sort level when several are active (aria-sort only
   *  covers the primary one), e.g. "Sort level 2, descending". `level` starts at 1. */
  sortLevelLabel?: (level: number, descending: boolean) => string;
  /** A column was resized (mouse drag, or Mod+←/→ in the header). */
  onColumnResize?: (columnId: string, width: number) => void;
  /** Commit an in-place edit (F2 on an editable cell). Resolves to an error message (translated)
   *  to keep the editor open and show it next to the cell, or `undefined` when saved. */
  onCellEdit?: (index: number, columnId: string, value: string) => Promise<string | undefined>;
  /** 'replace' (default): focus moves select, Esc clears. 'toggle': only Space/click toggle marks,
   *  Shift+click/arrow extend them, and moving focus never changes the selection. */
  selectionMode?: 'replace' | 'toggle';
  /** Rows that can't be selected (shown with aria-disabled). */
  isRowDisabled?: (row: R) => boolean;
  /** Space or click on a disabled row (e.g. announce why it can't be marked). */
  onDisabledPress?: (index: number) => void;
  selection: ReadonlySet<number>;
  onSelectionChange: (selection: Set<number>, activeIndex: number) => void;
  /** The focused (active) row changed — e.g. Mod+arrow moves focus without selecting. */
  onActiveChange?: (index: number) => void;
  /** Enter / double click. */
  onActivate?: (index: number) => void;
  /** Makes rows draggable; fill `e.dataTransfer` for the row at `index` (e.g. drop on a playlist).
   *  The keyboard alternative lives with the caller ("Add to playlist…"). */
  onRowDragStart?: (index: number, e: DragEvent) => void;
  /** Moves the active row (focus ring, aria-activedescendant) and scrolls to it; change `nonce` to
   *  apply again (e.g. after the caller moved rows). */
  focusRow?: { index: number; nonce: number };
  /** Changing this (e.g. the query) resets focus to the top and scrolls to the start. */
  resetKey?: string;
  /** Put the grid back where the user left it (per-list view memory): scroll offset and active row
   *  (`-1` = leave focus alone). Applied once per `nonce`, as soon as there are rows. */
  restore?: { top: number; active: number; nonce: number } | undefined;
  /** The vertical scroll offset changed (raw, unthrottled). */
  onScrollTop?: (top: number) => void;
  /** Shown instead of rows when `rowCount` is 0. */
  empty?: ReactNode;
  /** Text shown in loading rows (translated). */
  loadingLabel: string;
  rowHeight?: number;
  /** Type-ahead on the sort column (UX.md §2): the typed prefix (and the column to match) → the
   *  index of the first row whose value starts with it, or `null`. The grid holds no rows beyond its
   *  window, so the caller answers: client-side over what is loaded today, a backend lookup later. */
  onTypeAhead?: (prefix: string, columnId: string) => Promise<number | null>;
  /** Live-region text for a type-ahead result (translated); `index` is `null` when nothing matched. */
  typeAheadMessage?: (prefix: string, index: number | null) => string;
}

/** Rows rendered beyond the viewport (ADR-0004: 6–8). */
const OVERSCAN = 6;
/** Columns rendered beyond the viewport, and the count above which columns are virtualized. */
const COL_OVERSCAN = 1;
const COL_VIRTUALIZE_ABOVE = 12;
/** Vertical speed (px/ms) above which rows render as placeholders until scrolling settles: a
 *  scrollbar drag or wheel fling (≥ ~20 rows per frame), never a steady trackpad swipe (~7 px/ms). */
const FLING_SPEED = 30;
const FLING_IDLE_MS = 100;
/** A type-ahead sequence ends after this much silence. */
const TYPE_AHEAD_MS = 700;
/** -1 = the header row is active (keyboard sorting, APG grid). */
const HEADER = -1;
const MIN_WIDTH = 40;
const MAX_WIDTH = 1000;
const RESIZE_STEP = 16;

/** Case- and diacritics-insensitive form that type-ahead prefixes are compared in. */
export function foldForTypeAhead(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

/** A function with a stable identity that always calls the latest `fn` (keeps memo rows quiet). */
function useStable<A extends unknown[], T>(fn: (...args: A) => T): (...args: A) => T {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: A) => ref.current(...args), []);
}

/** One rendered column: its index, its left edge and its width. */
interface ColItem {
  index: number;
  start: number;
  width: number;
}

interface ViewportApi {
  scrollToIndex: (index: number) => void;
}

interface Editing {
  row: number;
  col: number;
  value: string;
  /** Why the last save was refused; shown next to the editor until the value changes. */
  error: string | null;
}

/**
 * Virtualized data grid implementing the WAI-ARIA APG grid pattern (ADR-0004, UX.md §2).
 *
 * - One tab stop; the active cell (or header cell) is exposed via `aria-activedescendant` and its
 *   row is always rendered (custom range extractor), so assistive tech never points at a missing
 *   element.
 * - Rows: ↑/↓, PageUp/PageDown, Home/End, Shift range, Mod toggle, Space, Mod+A, Escape, Enter.
 *   ←/→ move between cells; F2 edits the active cell when its column is editable (Enter saves,
 *   Escape cancels, Tab saves and moves to the next editable cell).
 * - Header (↑ from the first row): ←/→ pick a column, Enter/Space sort (Shift adds a sort level),
 *   Mod+←/→ resize, ↓ returns to the rows — sorting and resizing work without a mouse (2.1.1).
 * - The sticky header is accounted for in scrolling, so the active row is never hidden (2.4.11).
 */
export function Grid<R>({
  label,
  rowCount,
  columns,
  getRow,
  onRangeChange,
  sort = [],
  onSortChange,
  maxSorts = 3,
  onSortLimit,
  sortLevelLabel,
  onColumnResize,
  onCellEdit,
  selectionMode = 'replace',
  isRowDisabled,
  onDisabledPress,
  selection,
  onSelectionChange,
  onActiveChange,
  onActivate,
  onRowDragStart,
  focusRow,
  resetKey,
  restore,
  onScrollTop,
  empty,
  loadingLabel,
  rowHeight: rowHeightProp,
  onTypeAhead,
  typeAheadMessage,
}: GridProps<R>) {
  const idPrefix = useId();
  const scrollRef = useRef<HTMLDivElement>(null);
  const [active, setActive] = useState(0);
  const [activeCol, setActiveCol] = useState(0);
  const [headerCol, setHeaderCol] = useState(0);
  const [editing, setEditing] = useState<Editing | null>(null);
  /** Set while the editor is saving or closing, so the input's blur doesn't save again (or save a
   *  cancelled edit). */
  const closing = useRef(false);
  const anchor = useRef(0);
  /** Focus changes are only reported once the user has interacted with the grid. */
  const touched = useRef(false);
  // WCAG 1.4.4: rows follow the root font (24 px at 100 %) so zoomed text isn't clipped.
  const rootPx = useSyncExternalStore(subscribeRootFont, rootFontPx);
  const rowHeight = rowHeightProp ?? Math.round(1.5 * rootPx);
  const headerHeight = rowHeight + Math.round(rootPx / 4);
  /** True while a key moved the active row: its scrolling is not a fling. */
  const keyScroll = useRef(false);
  const totalWidth = useMemo(() => columns.reduce((sum, c) => sum + c.width, 0), [columns]);
  const col = Math.min(activeCol, Math.max(0, columns.length - 1));
  /** The windowing lives in `GridViewport`, so scrolling never re-renders this component. */
  const viewport = useRef<ViewportApi | null>(null);
  const scrollToIndex = useCallback((index: number) => viewport.current?.scrollToIndex(index), []);
  const [liveMessage, setLiveMessage] = useState('');
  const typeAhead = useRef({ prefix: '', at: 0, seq: 0 });

  useEffect(() => {
    if (touched.current && active !== HEADER) {
      onActiveChange?.(active);
    }
  }, [active, onActiveChange]);

  // New query → back to the top: the old active index means a different track now.
  // biome-ignore lint/correctness/useExhaustiveDependencies: reset only when resetKey changes
  useEffect(() => {
    setActive(0);
    setEditing(null);
    typeAhead.current.seq++;
    typeAhead.current.prefix = '';
    anchor.current = 0;
    touched.current = false;
    scrollRef.current?.scrollTo({ top: 0 });
  }, [resetKey]);

  const restored = useRef(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: once per nonce, when rows exist
  useEffect(() => {
    if (!restore || restore.nonce === restored.current || rowCount === 0) {
      return;
    }
    restored.current = restore.nonce;
    if (restore.active >= 0) {
      const next = Math.min(restore.active, rowCount - 1);
      touched.current = true;
      anchor.current = next;
      setActive(next);
    }
    scrollRef.current?.scrollTo({ top: restore.top });
  }, [restore?.nonce, rowCount]);

  useEffect(() => {
    if (active >= rowCount && active !== HEADER) {
      setActive(Math.max(0, rowCount - 1));
    }
  }, [active, rowCount]);

  // Keep the active cell (or header cell) horizontally in view: tables are wider than the pane, and
  // a focus indicator scrolled out of sight fails 2.4.7.
  const focusCol = active === HEADER ? headerCol : col;
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || !touched.current) {
      return;
    }
    let left = 0;
    for (let i = 0; i < focusCol; i++) {
      left += columns[i]?.width ?? 0;
    }
    const right = left + (columns[focusCol]?.width ?? 0);
    if (left < el.scrollLeft) {
      el.scrollLeft = left;
    } else if (right > el.scrollLeft + el.clientWidth) {
      el.scrollLeft = Math.min(left, right - el.clientWidth);
    }
  }, [focusCol, columns]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: applies when the caller bumps the nonce
  useEffect(() => {
    if (focusRow && rowCount > 0) {
      const next = Math.max(0, Math.min(rowCount - 1, focusRow.index));
      touched.current = true;
      keyScroll.current = true;
      requestAnimationFrame(() => {
        keyScroll.current = false;
      });
      setActive(next);
      scrollToIndex(next);
    }
  }, [focusRow?.nonce]);

  const toggle = selectionMode === 'toggle';
  const moveTo = useCallback(
    (index: number, mode: 'replace' | 'extend' | 'keep') => {
      if (rowCount === 0) {
        return;
      }
      const next = Math.max(0, Math.min(rowCount - 1, index));
      touched.current = true;
      setActive(next);
      scrollToIndex(next);
      if (toggle && mode === 'replace') {
        anchor.current = next;
      } else if (mode === 'replace') {
        anchor.current = next;
        onSelectionChange(new Set([next]), next);
      } else if (mode === 'extend') {
        const [a, b] = anchor.current < next ? [anchor.current, next] : [next, anchor.current];
        const span = new Set<number>(toggle ? selection : []);
        for (let i = a; i <= b; i++) {
          span.add(i);
        }
        onSelectionChange(span, next);
      }
    },
    [rowCount, scrollToIndex, onSelectionChange, toggle, selection],
  );

  const moveToRef = useRef(moveTo);
  moveToRef.current = moveTo;

  /** Plain: sort by this column only (toggling direction). Additive: add/toggle a sort level. */
  const sortBy = useCallback(
    (column: GridColumn<R> | undefined, additive: boolean) => {
      if (!column?.sortable || !onSortChange) {
        return;
      }
      const at = sort.findIndex((s) => s.columnId === column.id);
      if (!additive) {
        const current = sort[0]?.columnId === column.id ? sort[0] : undefined;
        onSortChange([{ columnId: column.id, descending: current ? !current.descending : false }]);
      } else if (at >= 0) {
        onSortChange(sort.map((s, i) => (i === at ? { ...s, descending: !s.descending } : s)));
      } else if (sort.length >= maxSorts) {
        onSortLimit?.(maxSorts);
      } else {
        onSortChange([...sort, { columnId: column.id, descending: false }]);
      }
    },
    [maxSorts, onSortChange, onSortLimit, sort],
  );

  const resize = useCallback(
    (index: number, delta: number) => {
      const column = columns[index];
      if (column && onColumnResize) {
        onColumnResize(column.id, Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, column.width + delta)));
      }
    },
    [columns, onColumnResize],
  );

  const startEdit = useCallback(
    (rowIndex: number, colIndex: number) => {
      const column = columns[colIndex];
      const row = getRow(rowIndex);
      if (!column?.edit || row === undefined || !onCellEdit) {
        return false;
      }
      closing.current = false;
      setEditing({ row: rowIndex, col: colIndex, value: column.edit(row), error: null });
      return true;
    },
    [columns, getRow, onCellEdit],
  );

  /** Saves the editor; `next` moves to the next/previous editable column after a successful save. */
  const commitEdit = useCallback(
    async (next?: 1 | -1) => {
      if (!editing || !onCellEdit || closing.current) {
        return;
      }
      closing.current = true;
      const column = columns[editing.col];
      const row = getRow(editing.row);
      const changed = column?.edit && row !== undefined && column.edit(row) !== editing.value;
      const error = changed && column ? await onCellEdit(editing.row, column.id, editing.value) : undefined;
      if (error !== undefined) {
        closing.current = false;
        setEditing((ed) => (ed ? { ...ed, error } : ed)); // keep the editor open, explain why
        return;
      }
      setEditing(null);
      if (next) {
        for (let c = editing.col + next; c >= 0 && c < columns.length; c += next) {
          if (columns[c]?.edit) {
            setActiveCol(c);
            startEdit(editing.row, c);
            return;
          }
        }
      }
      scrollRef.current?.focus({ preventScroll: true });
    },
    [columns, editing, getRow, onCellEdit, startEdit],
  );

  const cancelEdit = useCallback(() => {
    closing.current = true;
    setEditing(null);
    scrollRef.current?.focus({ preventScroll: true });
  }, []);

  const onHeaderKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      if (isModKey(e) && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
        resize(headerCol, e.key === 'ArrowLeft' ? -RESIZE_STEP : RESIZE_STEP);
        e.preventDefault();
        return;
      }
      switch (e.key) {
        case 'ArrowLeft':
          setHeaderCol((c) => Math.max(0, c - 1));
          break;
        case 'ArrowRight':
          setHeaderCol((c) => Math.min(columns.length - 1, c + 1));
          break;
        case 'Home':
          setHeaderCol(0);
          break;
        case 'End':
          setHeaderCol(columns.length - 1);
          break;
        case 'ArrowDown':
          setActiveCol(headerCol);
          moveTo(0, 'keep');
          break;
        case 'Enter':
        case ' ':
          sortBy(columns[headerCol], e.shiftKey);
          break;
        default:
          return;
      }
      e.preventDefault();
    },
    [columns, headerCol, moveTo, resize, sortBy],
  );

  const onKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      if (editing) {
        return; // the cell editor handles its own keys
      }
      if (active === HEADER) {
        onHeaderKeyDown(e);
        return;
      }
      const page = Math.max(
        1,
        Math.floor(((scrollRef.current?.clientHeight ?? 0) - headerHeight) / rowHeight) - 1,
      );
      if (onTypeAhead && e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
        const ta = typeAhead.current;
        const now = performance.now();
        const running = ta.prefix !== '' && now - ta.at < TYPE_AHEAD_MS;
        // A running sequence takes every character (Space and app-shortcut letters included); a new
        // one can't start with Space (marks the row) or a key an app shortcut owns (T = tag picker).
        if (running || (e.key !== ' ' && !isPlainShortcutKey(e.nativeEvent))) {
          e.preventDefault();
          ta.prefix = (running ? ta.prefix : '') + e.key;
          ta.at = now;
          const { prefix } = ta;
          const seq = ++ta.seq;
          void onTypeAhead(
            prefix,
            sort[0]?.columnId ?? columns.find((c) => c.sortable)?.id ?? columns[0]?.id ?? '',
          ).then(
            (index) => {
              if (seq !== ta.seq) {
                return; // a newer key or a new query superseded this lookup
              }
              if (index !== null) {
                moveToRef.current(index, 'replace');
              }
              setLiveMessage(typeAheadMessage?.(prefix, index) ?? '');
            },
            () => undefined,
          );
          return;
        }
      }
      const mode = e.shiftKey ? 'extend' : isModKey(e) ? 'keep' : 'replace';
      const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page };
      const step = steps[e.key];
      const plain = !e.shiftKey && !e.altKey && !isModKey(e);
      if (e.key === 'ArrowUp' && active === 0 && !e.shiftKey && onSortChange) {
        e.preventDefault();
        touched.current = true;
        setHeaderCol(col);
        setActive(HEADER);
        scrollRef.current?.scrollTo({ top: 0 });
      } else if (step !== undefined) {
        e.preventDefault();
        moveTo(active + step, mode);
      } else if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && plain) {
        e.preventDefault();
        touched.current = true;
        setActiveCol(Math.max(0, Math.min(columns.length - 1, col + (e.key === 'ArrowLeft' ? -1 : 1))));
      } else if (e.key === 'F2' && plain && rowCount > 0) {
        if (startEdit(active, col)) {
          e.preventDefault();
        }
      } else if (e.key === 'Home' || e.key === 'End') {
        e.preventDefault();
        moveTo(e.key === 'Home' ? 0 : rowCount - 1, mode);
      } else if (e.key === ' ') {
        e.preventDefault();
        const activeRow = getRow(active);
        if (activeRow !== undefined && isRowDisabled?.(activeRow)) {
          onDisabledPress?.(active);
          return;
        }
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
      } else if (e.key === 'Escape' && !toggle && selection.size > 0) {
        e.preventDefault();
        onSelectionChange(new Set(), active);
      } else if (e.key === 'Enter' && onActivate && rowCount > 0) {
        e.preventDefault();
        onActivate(active);
      }
    },
    [
      active,
      col,
      columns,
      editing,
      getRow,
      headerHeight,
      isRowDisabled,
      moveTo,
      onDisabledPress,
      onActivate,
      onHeaderKeyDown,
      onSelectionChange,
      onSortChange,
      onTypeAhead,
      rowCount,
      rowHeight,
      selection,
      sort,
      startEdit,
      toggle,
      typeAheadMessage,
    ],
  );

  const onRowMouseDown = useCallback(
    (index: number, colIndex: number, e: MouseEvent) => {
      touched.current = true;
      setActiveCol(colIndex);
      const clicked = getRow(index);
      if (toggle && !e.shiftKey && clicked !== undefined && isRowDisabled?.(clicked)) {
        setActive(index);
        onDisabledPress?.(index);
      } else if (e.shiftKey) {
        moveTo(index, 'extend');
      } else if (isModKey(e) || toggle) {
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
    [moveTo, onSelectionChange, selection, toggle, getRow, isRowDisabled, onDisabledPress],
  );

  /** Drag the header's right edge to resize (keyboard: Mod+←/→ in the header). */
  const onResizeStart = useCallback(
    (index: number, e: PointerEvent<HTMLDivElement>) => {
      const column = columns[index];
      if (!column || !onColumnResize) {
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      const startX = e.clientX;
      const startWidth = column.width;
      const move = (ev: globalThis.PointerEvent) =>
        onColumnResize(column.id, Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, startWidth + ev.clientX - startX)));
      const up = () => {
        window.removeEventListener('pointermove', move);
        window.removeEventListener('pointerup', up);
      };
      window.addEventListener('pointermove', move);
      window.addEventListener('pointerup', up);
    },
    [columns, onColumnResize],
  );

  const onEditChange = useCallback(
    (value: string) => setEditing((ed) => (ed ? { ...ed, value, error: null } : ed)),
    [],
  );
  const onEditCommit = useStable((next?: 1 | -1) => {
    void commitEdit(next);
  });
  const onEditCancel = useStable(cancelEdit);
  const onRowMouseDownStable = useStable(onRowMouseDown);
  const onDoubleClick = useStable((index: number) => onActivate?.(index));
  const onDragStart = useStable((index: number, e: DragEvent) => onRowDragStart?.(index, e));

  // A loading row renders only its first cell.
  const activeDescendant =
    active === HEADER
      ? `${idPrefix}-col-${headerCol}`
      : rowCount > 0
        ? `${idPrefix}-cell-${active}-${getRow(active) === undefined ? 0 : col}`
        : undefined;

  return (
    <div className="relative h-full w-full">
      <div
        ref={scrollRef}
        role="grid"
        aria-label={label}
        aria-rowcount={rowCount + 1}
        aria-colcount={columns.length}
        aria-multiselectable="true"
        aria-activedescendant={editing ? undefined : activeDescendant}
        tabIndex={0}
        onKeyDown={onKeyDown}
        onScroll={onScrollTop ? (e) => onScrollTop(e.currentTarget.scrollTop) : undefined}
        className="cf-grid group/grid relative h-full overflow-auto bg-surface outline-none focus-visible:outline-2 focus-visible:outline-focus focus-visible:-outline-offset-2"
        style={{ contain: 'strict' }}
      >
        <GridViewport
          idPrefix={idPrefix}
          scrollRef={scrollRef}
          apiRef={viewport}
          columns={columns}
          totalWidth={totalWidth}
          rowCount={rowCount}
          getRow={getRow}
          onRangeChange={onRangeChange}
          rowHeight={rowHeight}
          headerHeight={headerHeight}
          keyScroll={keyScroll}
          sort={sort}
          onSortChange={onSortChange}
          sortBy={sortBy}
          sortLevelLabel={sortLevelLabel}
          onColumnResize={onColumnResize}
          onResizeStart={onResizeStart}
          active={active}
          headerCol={headerCol}
          col={col}
          selection={selection}
          isRowDisabled={isRowDisabled}
          editing={editing}
          onEditChange={onEditChange}
          onEditCommit={onEditCommit}
          onEditCancel={onEditCancel}
          loadingLabel={loadingLabel}
          onRowMouseDown={onRowMouseDownStable}
          onDoubleClick={onDoubleClick}
          draggable={onRowDragStart !== undefined}
          onDragStart={onDragStart}
          empty={empty}
        />
      </div>
      {/* Outside the grid role (a grid's children are rows); announces type-ahead jumps. */}
      <output aria-live="polite" className="sr-only">
        {liveMessage}
      </output>
    </div>
  );
}

interface ViewportProps<R> {
  idPrefix: string;
  scrollRef: RefObject<HTMLDivElement | null>;
  apiRef: RefObject<ViewportApi | null>;
  columns: readonly GridColumn<R>[];
  totalWidth: number;
  rowCount: number;
  getRow: (index: number) => R | undefined;
  onRangeChange: (start: number, end: number) => void;
  rowHeight: number;
  headerHeight: number;
  keyScroll: RefObject<boolean>;
  sort: readonly GridSort[];
  onSortChange: ((sort: GridSort[]) => void) | undefined;
  sortBy: (column: GridColumn<R> | undefined, additive: boolean) => void;
  sortLevelLabel: ((level: number, descending: boolean) => string) | undefined;
  onColumnResize: ((columnId: string, width: number) => void) | undefined;
  onResizeStart: (index: number, e: PointerEvent<HTMLDivElement>) => void;
  active: number;
  headerCol: number;
  col: number;
  selection: ReadonlySet<number>;
  isRowDisabled: ((row: R) => boolean) | undefined;
  editing: Editing | null;
  onEditChange: (value: string) => void;
  onEditCommit: (next?: 1 | -1) => void;
  onEditCancel: () => void;
  loadingLabel: string;
  onRowMouseDown: (index: number, col: number, e: MouseEvent) => void;
  onDoubleClick: (index: number) => void;
  draggable: boolean;
  onDragStart: (index: number, e: DragEvent) => void;
  empty: ReactNode;
}

/**
 * The windowed part of the grid: header + rows. It owns the row and column virtualizers, so the
 * scroll offset is only ever read here (the grid root doesn't re-render while scrolling), and it
 * swaps rows for placeholders during a fast fling.
 */
function GridViewport<R>({
  idPrefix,
  scrollRef,
  apiRef,
  columns,
  totalWidth,
  rowCount,
  getRow,
  onRangeChange,
  rowHeight,
  headerHeight,
  keyScroll,
  sort,
  onSortChange,
  sortBy,
  sortLevelLabel,
  onColumnResize,
  onResizeStart,
  active,
  headerCol,
  col,
  selection,
  isRowDisabled,
  editing,
  onEditChange,
  onEditCommit,
  onEditCancel,
  loadingLabel,
  onRowMouseDown,
  onDoubleClick,
  draggable,
  onDragStart,
  empty,
}: ViewportProps<R>) {
  const activeRow = active === HEADER ? 0 : active;
  const focusCol = active === HEADER ? headerCol : col;

  // ---- rows ----
  const rangeExtractor = useCallback(
    (range: Range) => {
      const indexes = defaultRangeExtractor(range);
      if (rowCount > 0 && !indexes.includes(activeRow)) {
        indexes.push(activeRow);
        indexes.sort((a, b) => a - b);
      }
      return indexes;
    },
    [activeRow, rowCount],
  );
  const virtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => rowHeight,
    overscan: OVERSCAN,
    scrollMargin: headerHeight,
    scrollPaddingStart: headerHeight,
    rangeExtractor,
  });
  // biome-ignore lint/correctness/useExhaustiveDependencies: re-measure when the zoom changes the row size
  useEffect(() => {
    virtualizer.measure();
  }, [rowHeight, headerHeight, virtualizer]);
  const items = virtualizer.getVirtualItems();
  const first = virtualizer.range?.startIndex ?? 0;
  const last = virtualizer.range?.endIndex ?? 0;

  useEffect(() => {
    apiRef.current = { scrollToIndex: (index) => virtualizer.scrollToIndex(index, { align: 'auto' }) };
    return () => {
      apiRef.current = null;
    };
  }, [apiRef, virtualizer]);

  useEffect(() => {
    if (rowCount > 0) {
      onRangeChange(first, last);
    }
  }, [first, last, rowCount, onRangeChange]);

  // ---- columns: virtualized only when there are many; the focused column is always rendered ----
  const starts = useMemo(() => {
    let x = 0;
    return columns.map((c) => {
      const start = x;
      x += c.width;
      return start;
    });
  }, [columns]);
  const virtualCols = columns.length > COL_VIRTUALIZE_ABOVE;
  const colExtractor = useCallback(
    (range: Range) => {
      const indexes = defaultRangeExtractor(range);
      if (!indexes.includes(focusCol)) {
        indexes.push(focusCol);
        indexes.sort((a, b) => a - b);
      }
      return indexes;
    },
    [focusCol],
  );
  const colVirtualizer = useVirtualizer({
    horizontal: true,
    count: virtualCols ? columns.length : 0,
    getScrollElement: () => scrollRef.current,
    estimateSize: (i) => columns[i]?.width ?? 0,
    overscan: COL_OVERSCAN,
    rangeExtractor: colExtractor,
  });
  // Widths come from `columns`, not from measuring: drop the cached sizes when they change.
  // biome-ignore lint/correctness/useExhaustiveDependencies: `columns` is the trigger
  useEffect(() => {
    colVirtualizer.measure();
  }, [columns, colVirtualizer]);
  const colKey = virtualCols
    ? colVirtualizer
        .getVirtualItems()
        .map((v) => v.index)
        .join(',')
    : '';
  const colItems = useMemo<ColItem[]>(() => {
    const indexes = virtualCols ? colKey.split(',').map(Number) : columns.map((_, i) => i);
    return indexes.flatMap((index) => {
      const column = columns[index];
      return column ? [{ index, start: starts[index] ?? 0, width: column.width }] : [];
    });
  }, [virtualCols, colKey, columns, starts]);

  // ---- fast fling: placeholders until the scroll slows or goes idle ----
  const [fast, setFast] = useState(false);
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) {
      return;
    }
    let lastTop = el.scrollTop;
    let lastAt = performance.now();
    let flinging = false;
    let idle: ReturnType<typeof setTimeout> | undefined;
    const set = (next: boolean) => {
      if (flinging !== next) {
        flinging = next;
        setFast(next);
      }
    };
    const onScroll = () => {
      const now = performance.now();
      if (keyScroll.current) {
        lastTop = el.scrollTop; // keyboard paging (held PageDown) is not a fling
        lastAt = now;
        return;
      }
      const dt = now - lastAt;
      if (dt >= 8) {
        const speed = Math.abs(el.scrollTop - lastTop) / dt;
        lastTop = el.scrollTop;
        lastAt = now;
        if (speed > FLING_SPEED) {
          set(true);
        } else if (speed < FLING_SPEED / 2) {
          set(false); // decelerated: don't hold placeholders through the slow tail
        }
      }
      clearTimeout(idle);
      if (flinging) {
        idle = setTimeout(() => set(false), FLING_IDLE_MS);
      }
    };
    el.addEventListener('scroll', onScroll, { passive: true });
    return () => {
      el.removeEventListener('scroll', onScroll);
      clearTimeout(idle);
    };
  }, [scrollRef, keyScroll]);

  const headerId = (c: number) => `${idPrefix}-col-${c}`;

  return (
    <>
      <div role="rowgroup" className="sticky top-0 z-10 bg-surface-raised" style={{ width: totalWidth }}>
        <div
          role="row"
          aria-rowindex={1}
          className="flex border-border border-b"
          style={{ height: headerHeight }}
        >
          {withGaps(colItems, (item) => {
            const i = item.index;
            const column = columns[i];
            if (!column) {
              return null;
            }
            const level = sort.findIndex((s) => s.columnId === column.id);
            const s = level >= 0 ? sort[level] : undefined;
            // APG: aria-sort on the primary sort column only.
            const ariaSort = level === 0 && s ? (s.descending ? 'descending' : 'ascending') : 'none';
            const isActive = active === HEADER && headerCol === i;
            return (
              <div
                key={column.id}
                id={headerId(i)}
                role="columnheader"
                aria-colindex={i + 1}
                aria-sort={column.sortable ? ariaSort : undefined}
                aria-description={
                  s && sort.length > 1 ? sortLevelLabel?.(level + 1, s.descending) : undefined
                }
                data-active={isActive || undefined}
                className="relative flex shrink-0 items-center data-[active]:outline-2 data-[active]:outline-focus data-[active]:-outline-offset-2"
                style={{ width: column.width }}
              >
                {column.sortable && onSortChange ? (
                  <button
                    type="button"
                    tabIndex={-1}
                    onClick={(e) => sortBy(column, e.shiftKey)}
                    className={`flex h-full w-full min-w-0 items-center gap-1 px-2 font-semibold text-fg-muted hover:text-fg ${column.align === 'end' ? 'justify-end' : ''}`}
                  >
                    <span className="truncate">{column.header}</span>
                    {s &&
                      (s.descending ? (
                        <ArrowDown aria-hidden="true" size={12} className="shrink-0" />
                      ) : (
                        <ArrowUp aria-hidden="true" size={12} className="shrink-0" />
                      ))}
                    {s && sort.length > 1 && (
                      <span aria-hidden="true" className="shrink-0 text-xs">
                        {level + 1}
                      </span>
                    )}
                  </button>
                ) : (
                  <span className="truncate px-2 font-semibold text-fg-muted">{column.header}</span>
                )}
                {onColumnResize && (
                  <div
                    aria-hidden="true"
                    onPointerDown={(e) => onResizeStart(i, e)}
                    className="absolute top-0 right-0 h-full w-2.5 cursor-col-resize hover:bg-border-strong"
                  />
                )}
              </div>
            );
          })}
        </div>
      </div>

      {rowCount === 0 ? (
        <div role="rowgroup">
          <div role="row" aria-rowindex={2}>
            <div role="gridcell" aria-colspan={columns.length}>
              {empty}
            </div>
          </div>
        </div>
      ) : (
        <div
          role="rowgroup"
          style={{ height: virtualizer.getTotalSize(), width: totalWidth, position: 'relative' }}
        >
          {items.map((item) => {
            const top = item.start - headerHeight;
            const id = `${idPrefix}-row-${item.index}`;
            if (fast && item.index !== activeRow) {
              return <PlaceholderRow key={item.key} id={id} top={top} height={rowHeight} />;
            }
            const row = getRow(item.index);
            return (
              <GridRow
                key={item.key}
                id={id}
                idPrefix={idPrefix}
                index={item.index}
                top={top}
                height={rowHeight}
                row={row}
                columns={columns}
                colItems={colItems}
                active={item.index === active}
                activeCol={item.index === active ? col : -1}
                selected={selection.has(item.index)}
                disabled={row !== undefined && isRowDisabled?.(row) === true}
                editing={editing && editing.row === item.index ? editing : null}
                onEditChange={onEditChange}
                onEditCommit={onEditCommit}
                onEditCancel={onEditCancel}
                loadingLabel={loadingLabel}
                onMouseDown={onRowMouseDown}
                onDoubleClick={onDoubleClick}
                draggable={draggable}
                onDragStart={onDragStart}
              />
            );
          })}
        </div>
      )}
    </>
  );
}

/** Renders `render(item)` per column item, with a spacer wherever columns were skipped. */
function withGaps(colItems: readonly ColItem[], render: (item: ColItem) => ReactNode): ReactNode[] {
  const out: ReactNode[] = [];
  let x = 0;
  for (const item of colItems) {
    if (item.start > x) {
      out.push(
        <div
          key={`gap-${item.index}`}
          role="presentation"
          className="shrink-0"
          style={{ width: item.start - x }}
        />,
      );
    }
    out.push(render(item));
    x = item.start + item.width;
  }
  return out;
}

/** Stand-in for a row during a fast fling: the row box and a skeleton bar, no cell content. */
const PlaceholderRow = memo(function PlaceholderRow({
  id,
  top,
  height,
}: {
  id: string;
  top: number;
  height: number;
}) {
  return (
    <div
      id={id}
      role="row"
      aria-hidden="true"
      className="absolute right-0 left-0 flex items-center border-border/50 border-b"
      style={{ transform: `translateY(${top}px)`, height, contain: 'content', willChange: 'transform' }}
    >
      <div className="mx-2 h-2 w-1/4 rounded-sm bg-border-strong/40 motion-safe:animate-pulse" />
    </div>
  );
});

interface GridRowProps<R> {
  id: string;
  idPrefix: string;
  index: number;
  top: number;
  height: number;
  row: R | undefined;
  columns: readonly GridColumn<R>[];
  colItems: readonly ColItem[];
  active: boolean;
  activeCol: number;
  selected: boolean;
  disabled: boolean;
  editing: Editing | null;
  onEditChange: (value: string) => void;
  onEditCommit: (next?: 1 | -1) => void;
  onEditCancel: () => void;
  loadingLabel: string;
  onMouseDown: (index: number, col: number, e: MouseEvent) => void;
  onDoubleClick: (index: number) => void;
  draggable: boolean;
  onDragStart: (index: number, e: DragEvent) => void;
}

function GridRowInner<R>({
  id,
  idPrefix,
  index,
  top,
  height,
  row,
  columns,
  colItems,
  active,
  activeCol,
  selected,
  disabled,
  editing,
  onEditChange,
  onEditCommit,
  onEditCancel,
  loadingLabel,
  onMouseDown,
  onDoubleClick,
  draggable,
  onDragStart,
}: GridRowProps<R>) {
  const cellId = (c: number) => `${idPrefix}-cell-${index}-${c}`;
  return (
    <div
      id={id}
      role="row"
      aria-rowindex={index + 2}
      aria-selected={disabled ? undefined : selected}
      aria-disabled={disabled || undefined}
      data-active={active || undefined}
      data-editing={editing ? true : undefined}
      onDoubleClick={() => onDoubleClick(index)}
      draggable={draggable && !editing}
      onDragStart={draggable ? (e) => onDragStart(index, e) : undefined}
      className="cf-grid-row absolute left-0 flex border-border/50 border-b data-[editing]:z-20 data-[active]:outline-1 data-[active]:outline-focus data-[active]:-outline-offset-1 aria-selected:bg-selection aria-selected:text-selection-fg"
      // The editor's error bubble hangs below the row: paint containment would clip it.
      style={{
        transform: `translateY(${top}px)`,
        height,
        contain: editing ? 'none' : 'content',
        willChange: 'transform',
      }}
    >
      {row === undefined ? (
        <div
          role="gridcell"
          id={cellId(0)}
          data-active={active || undefined}
          className="px-2 opacity-70 data-[active]:outline-2 data-[active]:outline-focus data-[active]:-outline-offset-2"
          style={{ width: '100%' }}
        >
          {loadingLabel}
        </div>
      ) : (
        withGaps(colItems, ({ index: c }) => {
          const column = columns[c];
          if (!column) {
            return null;
          }
          return (
            <div
              key={column.id}
              id={cellId(c)}
              role="gridcell"
              aria-colindex={c + 1}
              data-active={c === activeCol || undefined}
              onMouseDown={(e) => onMouseDown(index, c, e)}
              className={`shrink-0 px-2 leading-6 data-[active]:outline-2 data-[active]:outline-focus data-[active]:-outline-offset-2 ${editing?.col === c ? 'relative' : 'truncate'} ${column.align === 'end' ? 'text-right' : ''}`}
              style={{ width: column.width }}
            >
              {editing?.col === c ? (
                <>
                  <input
                    // biome-ignore lint/a11y/noAutofocus: the user asked to edit this cell (F2)
                    autoFocus
                    aria-label={column.header}
                    aria-invalid={editing.error !== null || undefined}
                    aria-describedby={editing.error !== null ? `${id}-edit-error` : undefined}
                    value={editing.value}
                    onChange={(e) => onEditChange(e.target.value)}
                    onBlur={() => onEditCommit()}
                    onMouseDown={(e) => e.stopPropagation()}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        onEditCommit();
                      } else if (e.key === 'Escape') {
                        e.preventDefault();
                        onEditCancel();
                      } else if (e.key === 'Tab') {
                        e.preventDefault();
                        onEditCommit(e.shiftKey ? -1 : 1);
                      }
                    }}
                    className="h-full w-full bg-bg px-1 text-fg outline-2 outline-focus aria-[invalid]:outline-danger"
                  />
                  {editing.error !== null && (
                    <p
                      id={`${id}-edit-error`}
                      role="alert"
                      className="absolute top-full left-0 z-20 mt-0.5 w-max max-w-xs whitespace-normal rounded-sm border border-danger bg-surface-raised px-2 py-1 text-left text-danger text-xs shadow-md"
                    >
                      {editing.error}
                    </p>
                  )}
                </>
              ) : (
                column.cell(row)
              )}
            </div>
          );
        })
      )}
    </div>
  );
}

const GridRow = memo(GridRowInner) as typeof GridRowInner;

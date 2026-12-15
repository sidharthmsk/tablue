import {
  memo, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState,
  type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, type Ref,
} from 'react';
import type { MoveRequest, RowHeight, SortDir, TableRecord } from '../../shared/types.ts';
import type { ListState, RecordList } from '../stores/records.ts';
import { clickAction } from './clickEdit.ts';
import { startDrag } from '../ui/drag.ts';
import { Icon } from '../ui/Icon.tsx';
import { dropAt, isNoop, type Drop, type Span } from '../ui/reorder.ts';
import { CellContent } from './Cell.tsx';
import { attachmentsOf } from '../files/files.ts';
import { ADD_WIDTH, LEAD_WIDTH, MOBILE_LEAD_WIDTH, visibleColumns, type Column } from './columns.ts';
import type { CellContext } from './format.ts';
import { type GridMetrics, type Item, type Layout } from './layout.ts';
import { contains, isSingle, MAX_RANGE_ROWS, rectOf, sameCell, single, type Cell, type Range, type Rect } from './range.ts';
import { searchMatchLabel } from './searchMatch.ts';

/** Phones and upright tablets, matching the CSS breakpoint: there the primary column scrolls with the rest, as pinning it leaves little room. */
const narrowQuery = window.matchMedia('(max-width: 767px)');

function useNarrow() {
  const [narrow, setNarrow] = useState(narrowQuery.matches);
  useEffect(() => {
    const change = () => setNarrow(narrowQuery.matches);
    narrowQuery.addEventListener('change', change);
    return () => narrowQuery.removeEventListener('change', change);
  }, []);
  return narrow;
}

export interface ViewportHandle {
  focus(): void;
  /** Scrolls `cell` into view. */
  reveal(cell: Cell): void;
}

/** Selection mode: a checkbox per row instead of its number, and one in the header for every row. */
export interface Ticks {
  has: (id: string) => boolean;
  all: 'all' | 'some' | 'none';
  /** The view has too many records to tick them all. */
  allDisabled: boolean;
  onTick: (v: number, id: string, shift: boolean) => void;
  onTickAll: () => void;
}

type RowItem = Extract<Item, { kind: 'row' }>;
type GroupItem = Extract<Item, { kind: 'group' }>;

const OVERSCAN_ROWS = 10;
const ARIA_SORT = { asc: 'ascending', desc: 'descending' } as const;
/**
 * Browsers cap element height (Firefox near 17.9M px), so a million rows would
 * leave the end unreachable. Past this the body stays this tall and scrolling
 * maps onto the full layout by a scale factor.
 */
const MAX_BODY = 15_000_000;
const BASE_STEP = 1_000_000;
/** How long ⌘V waits for a paste event before reading the clipboard itself (WebKit). */
const PASTE_FALLBACK_MS = 100;

function cellAt(target: EventTarget): Cell | null {
  const el = target as HTMLElement;
  const cell = el.closest?.<HTMLElement>('[data-col]');
  const row = el.closest?.<HTMLElement>('[data-v]');
  return cell && row ? { v: Number(row.dataset.v), col: Number(cell.dataset.col) } : null;
}

/**
 * Renders only the rows and columns in view. The header and footer stick to
 * the top and bottom; row numbers and the primary column stick to the left.
 * The cell being edited always renders, so scrolling never unmounts its editor.
 */
export function Viewport({
  ref, id, columns, layout, rowHeight, metrics, state, list, ctx, range, onRange, editing, renderEditor,
  onEdit, onClear, onCopy, onPasteText, onFill, onRowMenu, onSelectRow, onOpenRecord, sortOf, tint, renderHeader, onHeaderMenu, renderGroup, renderTotal, addField, addRow,
  count, empty, overlay, loading = false, resetKey, sheetOpen = false, openRecordId, snippets, searchQuery, ticks, onMoveRow, onDropRow, onMoveColumn,
}: {
  ref?: Ref<ViewportHandle>;
  id: string;
  columns: Column[];
  layout: Layout;
  rowHeight: RowHeight;
  /** Heights at the current text size. */
  metrics: GridMetrics;
  state: ListState;
  list: RecordList;
  ctx: CellContext;
  range: Range | null;
  onRange: (range: Range | null) => void;
  /** The cell being edited, if any. */
  editing: Cell | null;
  renderEditor: (cell: Cell) => ReactNode;
  /** Enter, a typed key (which replaces the value) or a double-click. */
  onEdit: (cell: Cell, typed: string | null) => void;
  /** Delete or Backspace. */
  onClear: () => void;
  /** ⌘C or Ctrl+C. */
  onCopy: () => void;
  /** ⌘V or Ctrl+V, with the clipboard's text. */
  onPasteText?: (text: string) => void;
  /** The fill handle was dragged: copy the source rows down through `to`. */
  onFill?: (from: Rect, to: Rect) => void;
  /** The row was right-clicked; `anchor` is its lead cell and `at` the pointer. */
  onRowMenu?: (v: number, anchor: HTMLElement, at?: { x: number; y: number }) => void;
  /** The lead checkbox was clicked outside selection mode: start it with this row. */
  onSelectRow?: (v: number, id: string) => void;
  /** The expand icon beside a row number. */
  onOpenRecord?: (id: string) => void;
  sortOf: (fieldId: string) => SortDir | null;
  /** Columns the view filters or sorts by, tinted as in Airtable. */
  tint?: (fieldId: string) => 'filter' | 'sort' | null;
  renderHeader: (col: Column) => ReactNode;
  /** A right-click on a column header: its menu opens over the header. */
  onHeaderMenu?: (col: number, anchor: HTMLElement) => void;
  renderGroup: (group: number) => ReactNode;
  renderTotal: (col: Column) => ReactNode;
  addField: ReactNode;
  /** A row after the last one, such as a "New record" button. */
  addRow?: ReactNode;
  /** Shown in the footer under the row numbers and primary column. */
  count: ReactNode;
  /** Shown when there are no rows. */
  empty: ReactNode;
  /** Floats over the grid, positioned against it rather than the page, and stays put as the grid scrolls. */
  overlay?: ReactNode;
  /** The first page hasn't arrived: show placeholder rows. */
  loading?: boolean;
  /** Scrolls back to the top when it changes. */
  resetKey: string;
  /** A desktop record sheet reserves space instead of covering columns. */
  sheetOpen?: boolean;
  /** The record currently open in the side panel. */
  openRecordId?: string | null;
  /** File-text search excerpts by record ID. */
  snippets: Readonly<Record<string, string>>;
  /** Active search terms, highlighted in snippets. */
  searchQuery?: string;
  ticks?: Ticks;
  /** Alt+Up or Alt+Down moved the selected row one place; false when it can't move. Unset when rows can't move (#27). */
  onMoveRow?: (v: number, delta: -1 | 1) => boolean;
  /** A row dragged by its number was dropped next to another. Unset when rows can't move. */
  onDropRow?: (id: string, drop: Drop) => void;
  /** A column was dragged by its header, or Alt+Left or Alt+Right moved the selected one, next to another (#27). */
  onMoveColumn?: (fieldId: string, body: MoveRequest) => void;
}) {
  const el = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, left: 0, width: 0, height: 0 });
  const dragging = useRef(false);
  /** The last press on a cell, for the click that follows it (#64). */
  const press = useRef<{ cell: Cell; pointerType: string; wasFocus: boolean } | null>(null);
  const narrow = useNarrow();
  const pasteFallback = useRef<ReturnType<typeof setTimeout> | null>(null);
  const height = metrics.rows[rowHeight];
  // A row or column being dragged, and where its drop marker is.
  const [rowDrag, setRowDrag] = useState<{ id: string; drop: Drop | null } | null>(null);
  const [colDrag, setColDrag] = useState<{ id: string; drop: Drop | null } | null>(null);

  useLayoutEffect(() => {
    const node = el.current!;
    const measure = () => setView((v) => ({ ...v, width: node.clientWidth, height: node.clientHeight }));
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (el.current) el.current.scrollTop = 0;
  }, [resetKey]);

  // The fill handle's drag: the selection it started from, and the rows it now reaches.
  const [fill, setFill] = useState<{ from: Rect; bottom: number } | null>(null);
  const fillRef = useRef(fill);
  fillRef.current = fill;
  const onFillRef = useRef(onFill);
  onFillRef.current = onFill;
  // A press anywhere but a row, the header, the footer or something floating over the grid drops the selection.
  // It stays for presses inside the grid; an outside press clears it even while a cell is being edited (the
  // editor's blur saves the value on its own). Gating the effect on "not editing" used to miss that press
  // entirely, because the blur that ended the edit happened after the pointerdown had gone by.
  const selected = range !== null;
  useEffect(() => {
    if (!selected) return;
    const down = (e: globalThis.PointerEvent) => {
      const target = e.target instanceof Element ? e.target : null;
      if (target?.closest('[data-v], .tb-grid__header, .tb-grid__footer, .tb-popover, .tb-dialog, .tb-toasts')) return;
      onRange(null);
    };
    document.addEventListener('pointerdown', down);
    return () => document.removeEventListener('pointerdown', down);
  }, [selected, onRange]);

  useEffect(() => {
    const up = () => {
      dragging.current = false;
      const f = fillRef.current;
      if (!f) return;
      setFill(null);
      if (f.bottom > f.from.bottom) onFillRef.current?.(f.from, { ...f.from, top: f.from.bottom + 1, bottom: f.bottom });
    };
    document.addEventListener('pointerup', up);
    return () => document.removeEventListener('pointerup', up);
  }, []);

  const primary = columns[0];
  const leadWidth = narrow && !ticks ? MOBILE_LEAD_WIDTH : LEAD_WIDTH;
  const addWidth = narrow || sheetOpen ? 0 : ADD_WIDTH;
  const frozenWidth = leadWidth + (primary?.width ?? 0);
  /** What stays pinned at the left edge as the grid scrolls sideways. */
  const pinnedWidth = narrow ? leadWidth : frozenWidth;
  const last = columns[columns.length - 1];
  const totalWidth = (last ? last.left + last.width : leadWidth) + addWidth;
  let [from, to] = visibleColumns(columns, view.left + pinnedWidth, view.left + view.width);
  if (editing && editing.col > 0) {
    from = Math.min(from, editing.col);
    to = Math.max(to, editing.col + 1);
  }
  const shown = columns.slice(from, to).map((c, i) => ({ c, col: from + i }));
  const spacer = shown.length > 0 ? shown[0].c.left - frozenWidth : 0;

  const bodyHeight = Math.min(layout.height, MAX_BODY);
  const addHeight = metrics.rows.short;
  const visible = Math.max(1, view.height - metrics.header - metrics.footer);
  const k = layout.height <= MAX_BODY ? 1 : (layout.height - visible) / (bodyHeight - visible);
  const virtualTop = view.top * k;
  const shift = virtualTop - view.top;
  // Rows sit in a container at `base - shift`, placed relative to `base`. Past MAX_BODY the shift changes on every
  // scroll, but `base` only every BASE_STEP, so a row's own position (a memoized prop) rarely changes, and nothing
  // is laid out past the browser's limit of about 33M px.
  const base = Math.floor(virtualTop / BASE_STEP) * BASE_STEP;
  const bodyTop = virtualTop - metrics.header;
  const overscan = OVERSCAN_ROWS * height;
  const items = layout.itemsIn(bodyTop - overscan, bodyTop + view.height + overscan);
  if (editing && editing.v < layout.rows && !items.some((it) => it.kind === 'row' && it.v === editing.v)) {
    items.push({ kind: 'row', v: editing.v, ...layout.row(editing.v) });
  }
  const pages = [...new Set(items.flatMap((it) => (it.kind === 'row' ? [Math.floor(it.offset / list.pageSize)] : [])))];
  const pagesKey = pages.join(',');
  useEffect(() => {
    void list.ensure(pages);
  }, [list, pagesKey, state.pages, state.total]);

  const rect = range ? rectOf(range) : null;
  const many = range !== null && !isSingle(range);
  const rowCount = 1 + layout.rows + layout.headers + 1;
  const ariaRow = (it: RowItem) => (layout.headers > 0 ? it.v + it.group + 3 : it.v + 2);
  const cellStyle = (c: Column, frozen: boolean): CSSProperties => (frozen ? { left: narrow ? 0 : leadWidth, width: c.width } : { width: c.width });
  const spacerCell = spacer > 0 && <div style={{ flex: 'none', width: spacer }} />;

  function row(it: RowItem) {
    const rec = list.recordAt(it.offset);
    const inRect = rect !== null && it.v >= rect.top && it.v <= rect.bottom;
    const editingCol = editing && editing.v === it.v ? editing.col : -1;
    const fillHere = fill !== null && it.v > fill.from.bottom && it.v <= fill.bottom;
    // The edited row is keyed by record, so a live insert above it doesn't remount the editor and lose the draft.
    return (
      <Row
        key={rec && editingCol >= 0 ? rec.id : `r${it.offset}`}
        gridId={id}
        v={it.v}
        index={it.index}
        ariaRowIndex={ariaRow(it)}
        top={it.top - base}
        height={height}
        width={totalWidth}
        leadWidth={leadWidth}
        primaryLeft={narrow ? 0 : leadWidth}
        narrow={narrow}
        rec={rec}
        columns={columns}
        from={from}
        to={to}
        spacer={spacer}
        ctx={ctx}
        selLeft={inRect ? rect.left : -1}
        selRight={inRect ? rect.right : -1}
        focusCol={range && range.focus.v === it.v ? range.focus.col : -1}
        many={many}
        tints={tints}
        fillLeft={fillHere ? fill.from.left : -1}
        fillRight={fillHere ? fill.from.right : -1}
        handleCol={onFill && !editing && !fill && rect !== null && it.v === rect.bottom ? rect.right : -1}
        editingCol={editingCol}
        renderEditor={editingCol >= 0 ? renderEditor : undefined}
        tickMode={ticks !== undefined}
        ticked={!!(ticks && rec && ticks.has(rec.id))}
        canSelect={onSelectRow !== undefined}
        hasOpen={onOpenRecord !== undefined}
        openRecordId={openRecordId}
        snippet={rec ? snippets[rec.id] : undefined}
        searchQuery={searchQuery}
        actions={rowActions}
        movable={onDropRow !== undefined && ticks === undefined}
        lifted={rowDrag !== null && rec?.id === rowDrag.id}
        dropSide={rowDrag?.drop && rec?.id === rowDrag.drop.marker.id ? rowDrag.drop.marker.side : undefined}
      />
    );
  }

  // A row number's buttons hand focus back to the grid, so its keys keep working after a click or a closed menu.
  function keepFocus() {
    el.current?.focus({ preventScroll: true });
  }

  // Rows are memoized, so they get one set of handlers for the grid's life, reading the latest props when called.
  const latest = useRef({ onRowMenu, onSelectRow, onOpenRecord, ticks, onDropRow, dragRow, rect });
  latest.current = { onRowMenu, onSelectRow, onOpenRecord, ticks, onDropRow, dragRow, rect };
  const rowActions = useMemo<RowActions>(() => ({
    menu: (v, anchor) => latest.current.onRowMenu?.(v, anchor),
    select: (v, rid) => latest.current.onSelectRow?.(v, rid),
    open: (rid) => latest.current.onOpenRecord?.(rid),
    tick: (v, rid, shift) => latest.current.ticks?.onTick(v, rid, shift),
    drag: (e, rid) => latest.current.dragRow(e, rid),
    fill: () => {
      const from = latest.current.rect;
      if (from) setFill({ from, bottom: from.bottom });
    },
    keepFocus,
  }), []);
  // Which columns a filter or sort tints, as one string so rows only render again when it changes.
  const tints = columns.map((c) => tint?.(c.field.id) ?? '').join('|');

  function group(it: GroupItem) {
    return (
      <div key={`g${it.group}`} role="row" aria-rowindex={it.v + it.group + 2} className="tb-grid__group" style={{ top: it.top - base, width: totalWidth }}>
        <div role="gridcell" aria-colspan={columns.length} className="tb-grid__group-cell" style={{ maxWidth: view.width }}>
          {renderGroup(it.group)}
        </div>
      </div>
    );
  }

  const header = (c: Column, col: number) => {
    const dir = sortOf(c.field.id);
    return (
      <div
        key={c.field.id}
        role="columnheader"
        aria-colindex={col + 1}
        aria-sort={dir ? ARIA_SORT[dir] : undefined}
        data-field={c.field.id}
        className={[
          'tb-cell',
          col === columns.length - 1 && 'tb-cell--last',
          col === 0 && 'tb-cell--frozen',
          (c.field.type === 'number' || c.field.type === 'currency') && 'tb-cell--number',
          rect && col >= rect.left && col <= rect.right && 'tb-cell--current',
          tint?.(c.field.id) && `tb-cell--tint-${tint(c.field.id)}`,
          colDrag?.id === c.field.id && 'tb-cell--lifted',
          colDrag?.drop?.marker.id === c.field.id && `tb-cell--drop-${colDrag.drop.marker.side}`,
        ].filter(Boolean).join(' ')}
        style={cellStyle(c, col === 0)}
        onPointerDown={col > 0 && onMoveColumn ? (e) => dragColumn(e, col) : undefined}
        onContextMenu={onHeaderMenu ? (e) => { e.preventDefault(); onHeaderMenu(col, e.currentTarget); } : undefined}
      >
        {renderHeader(c)}
      </div>
    );
  };

  function scrollIntoView(s: Cell) {
    const node = el.current;
    if (!node) return;
    const top = layout.row(s.v).top;
    const vTop = node.scrollTop * k;
    if (top < vTop) node.scrollTop = top / k;
    else if (metrics.header + top + height > vTop + node.clientHeight - metrics.footer) {
      node.scrollTop = (metrics.header + top + height - node.clientHeight + metrics.footer) / k;
    }
    const c = columns[s.col];
    if ((s.col > 0 || narrow) && c) {
      if (c.left - pinnedWidth < node.scrollLeft) node.scrollLeft = c.left - pinnedWidth;
      else if (c.left + c.width > node.scrollLeft + node.clientWidth) node.scrollLeft = c.left + c.width - node.clientWidth;
    }
  }

  useImperativeHandle(ref, () => ({
    focus: () => el.current?.focus({ preventScroll: true }),
    reveal: scrollIntoView,
  }));

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.target !== e.currentTarget) return;
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === 'v' && onPasteText) {
      // The paste event normally follows; WebKit doesn't send it to a div, so read the clipboard after a moment.
      pasteFallback.current = setTimeout(() => {
        pasteFallback.current = null;
        navigator.clipboard?.readText().then(onPasteText, () => {});
      }, PASTE_FALLBACK_MS);
      return;
    }
    if (layout.rows === 0 || columns.length === 0) return;
    const lastRow = layout.rows - 1;
    const lastCol = columns.length - 1;
    const page = Math.max(1, Math.floor((view.height - metrics.header - metrics.footer) / height));
    if (!range) {
      if (['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) {
        e.preventDefault();
        onRange(single({ v: 0, col: 0 }));
        scrollIntoView({ v: 0, col: 0 });
      }
      return;
    }
    const f = range.focus;
    // Shift+F10 and the ContextMenu key open the row's menu, the keyboard's way into Open record,
    // Select, Insert above/below and Delete.
    if (onRowMenu && (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))) {
      e.preventDefault();
      onRowMenu(f.v, el.current?.querySelector<HTMLElement>(`[data-v="${f.v}"]`) ?? el.current!);
      return;
    }
    const go = (cell: Cell, extend: boolean) => {
      e.preventDefault();
      onRange(extend ? { anchor: range.anchor, focus: cell } : single(cell));
      scrollIntoView(cell);
    };
    // Alt+arrows move the selected row or column one place, and the selection goes with it.
    if (e.altKey && !mod && !e.shiftKey && e.key.startsWith('Arrow')) {
      const delta = e.key === 'ArrowUp' || e.key === 'ArrowLeft' ? -1 : 1;
      if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
        e.preventDefault();
        if (onMoveRow?.(f.v, delta)) go({ ...f, v: f.v + delta }, false);
      } else {
        e.preventDefault();
        const to = f.col + delta;
        // The primary column stays first.
        if (!onMoveColumn || f.col === 0 || to < 1 || to > lastCol) return;
        onMoveColumn(columns[f.col].field.id, delta < 0 ? { before: columns[to].field.id } : { after: columns[to].field.id });
        go({ ...f, col: to }, false);
      }
      return;
    }
    switch (e.key) {
      case 'ArrowDown': return go({ ...f, v: mod ? lastRow : Math.min(lastRow, f.v + 1) }, e.shiftKey);
      case 'ArrowUp': return go({ ...f, v: mod ? 0 : Math.max(0, f.v - 1) }, e.shiftKey);
      case 'ArrowRight': return go({ ...f, col: mod ? lastCol : Math.min(lastCol, f.col + 1) }, e.shiftKey);
      case 'ArrowLeft': return go({ ...f, col: mod ? 0 : Math.max(0, f.col - 1) }, e.shiftKey);
      case 'Home': return go({ ...f, col: 0 }, e.shiftKey);
      case 'End': return go({ ...f, col: lastCol }, e.shiftKey);
      case 'PageDown': return go({ ...f, v: Math.min(lastRow, f.v + page) }, e.shiftKey);
      case 'PageUp': return go({ ...f, v: Math.max(0, f.v - page) }, e.shiftKey);
      case 'Enter':
        e.preventDefault();
        onEdit(f, null);
        return;
      case ' ': {
        // Space expands the record, as in Airtable; a checkbox toggles instead.
        if (columns[f.col]?.field.type === 'checkbox') break;
        e.preventDefault();
        const rec = list.recordAt(layout.row(f.v).offset);
        if (rec && onOpenRecord) onOpenRecord(rec.id);
        return;
      }
      case 'Escape':
        e.preventDefault();
        onRange(isSingle(range) ? null : single(f));
        return;
      case 'Delete':
      case 'Backspace':
        e.preventDefault();
        onClear();
        return;
    }
    if (mod && e.key.toLowerCase() === 'c') {
      e.preventDefault();
      onCopy();
    } else if (!(e.metaKey || (e.ctrlKey && !e.altKey)) && e.key.length === 1 && e.key !== '/' && e.key !== '?' && !e.defaultPrevented) {
      // "/" opens the view's search and "?" the shortcuts, instead of typing (Enter, then type, to start a value with them).
      // AltGr reports Ctrl+Alt, so Ctrl with Alt is still typing.
      e.preventDefault();
      onEdit(f, e.key);
    }
  }

  function onPointerDown(e: PointerEvent<HTMLDivElement>) {
    if (e.button !== 0) return;
    const cell = cellAt(e.target);
    press.current = null;
    if (!cell) return;
    if (editing && sameCell(editing, cell)) {
      // Keep focus in the editor: a press on its cell shouldn't move focus to the grid under an open popover.
      if (!(e.target as HTMLElement).closest('input, textarea')) e.preventDefault();
      return;
    }
    // Links in cells don't take focus: the grid keeps the keyboard, and only ⌘/Ctrl+click opens them.
    if (!(e.target as HTMLElement).closest('button')) {
      e.preventDefault();
      // Focusing the grid first blurs an open inline editor, which commits it.
      el.current!.focus({ preventScroll: true });
    }
    const wasFocus = range !== null && isSingle(range) && sameCell(range.focus, cell);
    onRange(e.shiftKey && range ? { anchor: range.anchor, focus: cell } : single(cell));
    // A finger that moves scrolls the grid, so only a mouse or pen drags out a range.
    dragging.current = !e.shiftKey && e.pointerType !== 'touch';
    press.current = { cell, pointerType: e.pointerType, wasFocus };
  }

  function onPointerMove(e: PointerEvent<HTMLDivElement>) {
    if (fill) {
      const cell = cellAt(e.target);
      if (cell) setFill({ ...fill, bottom: Math.max(fill.from.bottom, Math.min(cell.v, fill.from.top + MAX_RANGE_ROWS - 1)) });
      return;
    }
    if (!dragging.current || !range || (e.buttons & 1) === 0) return;
    const cell = cellAt(e.target);
    if (cell && !sameCell(cell, range.focus)) onRange({ anchor: range.anchor, focus: cell });
  }

  /** The on-screen items of `selector` other than `id`, along one axis. */
  function spans(selector: string, attr: string, id: string, axis: 'x' | 'y'): Span[] {
    return [...(el.current?.querySelectorAll<HTMLElement>(selector) ?? [])]
      .filter((node) => node.dataset[attr] && node.dataset[attr] !== id)
      .map((node) => {
        const r = node.getBoundingClientRect();
        return axis === 'x' ? { id: node.dataset[attr]!, start: r.left, end: r.right } : { id: node.dataset[attr]!, start: r.top, end: r.bottom };
      })
      .sort((a, b) => a.start - b.start);
  }

  /** Drags a row by its number. Positions are read on every move: nothing shifts until the drop. */
  function dragRow(e: PointerEvent<HTMLElement>, rid: string) {
    if (!onDropRow || e.button !== 0) return;
    const source = e.currentTarget.closest<HTMLElement>('.tb-grid__row')!;
    const offset = list.offsetOf(rid);
    if (offset === undefined) return;
    let drop: Drop | null = null;
    startDrag(e.nativeEvent, source, {
      onStart: () => setRowDrag({ id: rid, drop: null }),
      onMove: (_x, y) => {
        const next = dropAt(spans('.tb-grid__row[data-id]', 'id', rid, 'y'), y);
        drop = next && !isNoop(next.body, list.idAt(offset - 1), list.idAt(offset + 1)) ? next : null;
        setRowDrag({ id: rid, drop });
      },
      onDrop: () => {
        setRowDrag(null);
        if (drop) latest.current.onDropRow?.(rid, drop);
      },
      onCancel: () => setRowDrag(null),
      scrollers: () => (el.current ? [el.current] : []),
    });
  }

  /** Drags a column by its header, among the columns after the primary one. */
  function dragColumn(e: PointerEvent<HTMLDivElement>, col: number) {
    if (!onMoveColumn || col === 0 || e.button !== 0 || (e.target as HTMLElement).closest('.tb-col-resize')) return;
    const fieldId = columns[col].field.id;
    const prev = col > 1 ? columns[col - 1].field.id : undefined;
    const next = columns[col + 1]?.field.id;
    let drop: Drop | null = null;
    startDrag(e.nativeEvent, e.currentTarget, {
      onStart: () => setColDrag({ id: fieldId, drop: null }),
      onMove: (x) => {
        const next2 = dropAt(spans('.tb-grid__header [data-field]:not(.tb-cell--frozen)', 'field', fieldId, 'x'), x);
        drop = next2 && !isNoop(next2.body, prev, next) ? next2 : null;
        setColDrag({ id: fieldId, drop });
      },
      onDrop: () => {
        setColDrag(null);
        if (drop) onMoveColumn(fieldId, drop.body);
      },
      onCancel: () => setColDrag(null),
      scrollers: () => (el.current ? [el.current] : []),
    });
  }

  const active =
    range !== null &&
    items.some((it) => it.kind === 'row' && it.v === range.focus.v) &&
    (range.focus.col === 0 || (range.focus.col >= from && range.focus.col < to));

  return (
    <div className={sheetOpen ? 'tb-grid-wrap tb-grid-wrap--sheet' : 'tb-grid-wrap'}>
      <div
        ref={el}
        className={`tb-grid tb-grid--${rowHeight}${ticks ? ' tb-grid--selecting' : ''}${view.left > 0 ? ' tb-grid--scrolled-x' : ''}${view.top > 0 ? ' tb-grid--scrolled-y' : ''}`}
        style={{ '--tb-grid-header': `${metrics.header}px`, '--tb-grid-footer': `${metrics.footer}px`, '--tb-grid-group': `${metrics.group}px` } as CSSProperties}
        role="grid"
        aria-label="Records"
        aria-multiselectable="true"
        aria-rowcount={rowCount}
        aria-colcount={columns.length}
        aria-activedescendant={active ? `${id}-${range.focus.v}-${range.focus.col}` : undefined}
        tabIndex={0}
        onScroll={(e) => {
          const node = e.currentTarget;
          setView((v) => ({ ...v, top: node.scrollTop, left: node.scrollLeft }));
        }}
        onKeyDown={onKeyDown}
        onPaste={(e) => {
          if (!onPasteText || e.target !== e.currentTarget) return;
          e.preventDefault();
          if (pasteFallback.current) clearTimeout(pasteFallback.current);
          pasteFallback.current = null;
          onPasteText(e.clipboardData.getData('text/plain'));
        }}
      >
        <div role="row" aria-rowindex={1} className="tb-grid__header" style={{ width: '100%', minWidth: totalWidth }}>
          {ticks ? (
          <div role="gridcell" className="tb-cell tb-cell--frozen tb-cell--lead" style={{ left: 0, width: leadWidth }} onFocus={keepFocus}>
            <input
              type="checkbox"
              className="tb-checkbox"
              tabIndex={-1}
              aria-label="Select all"
              title={ticks.allDisabled ? `Select all works on views with at most ${MAX_RANGE_ROWS.toLocaleString()} records` : undefined}
              disabled={ticks.allDisabled && ticks.all === 'none'}
              checked={ticks.all === 'all'}
              ref={(input) => {
                if (input) input.indeterminate = ticks.all === 'some';
              }}
              onChange={ticks.onTickAll}
            />
          </div>
        ) : (
          <div role="gridcell" className="tb-cell tb-cell--frozen tb-cell--lead" aria-hidden="true" style={{ left: 0, width: leadWidth }} />
        )}
          {primary && header(primary, 0)}
          {spacerCell}
          {shown.map(({ c, col }) => header(c, col))}
          {addWidth > 0 && <div role="gridcell" className="tb-cell tb-cell--add" style={{ width: addWidth }}>{addField}</div>}
          <div className="tb-grid__filler" aria-hidden="true" />
        </div>
        <div
          className="tb-grid__body"
          style={{
            height: loading ? 12 * height : bodyHeight + (addRow && !empty ? addHeight : 0),
            // Fill the viewport, so the footer sits at the bottom even with a few rows.
            minHeight: empty || loading ? undefined : Math.max(0, view.height - metrics.header - metrics.footer - 1),
            width: '100%',
            minWidth: totalWidth,
          }}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          // One click edits a cell, and toggles a checkbox (#64). The press selected it; the release edits, so a drag still
          // selects a range (it ends on another cell, or on the row or body) and a swipe that scrolls the grid edits nothing.
          onClick={(e) => {
            const p = press.current;
            press.current = null;
            // A link in a cell opens with Ctrl or ⌘ held; a plain click selects or edits the cell.
            if ((e.target as HTMLElement).closest('a') && !e.metaKey && !e.ctrlKey) e.preventDefault();
            const cell = cellAt(e.target);
            // On a phone, the first tap selects a row and the second tap on its title opens the record.
            if (narrow && !editing && p?.pointerType === 'touch' && p.wasFocus && cell?.col === 0) {
              const id = list.recordAt(layout.row(cell.v).offset)?.id;
              if (id) onOpenRecord?.(id);
              return;
            }
            const action = clickAction({
              down: p?.cell ?? null,
              up: cell,
              editing,
              type: cell ? columns[cell.col]?.field.type : undefined,
              pointerType: p?.pointerType ?? 'mouse',
              wasFocus: p?.wasFocus ?? false,
              shift: e.shiftKey,
              mod: e.metaKey || e.ctrlKey,
              detail: e.detail,
              onControl: !!(e.target as HTMLElement).closest('a, button, input'),
            });
            if (action !== 'none' && cell) onEdit(cell, null);
          }}
          onContextMenu={(e) => {
            const target = e.target as HTMLElement;
            const rowEl = target.closest<HTMLElement>('[data-v]');
            // An editor's input keeps the browser's own menu.
            if (!rowEl || !onRowMenu || target.closest('input, textarea')) return;
            e.preventDefault();
            // In selection mode the row number is a tick box rather than a menu button; the row itself anchors the menu.
            const anchor = rowEl.querySelector<HTMLElement>('.tb-lead, .tb-lead--tick') ?? rowEl;
            const cell = cellAt(target);
            if (cell && !(rect && contains(rect, cell))) onRange(single(cell));
            onRowMenu(Number(rowEl.dataset.v), anchor, { x: e.clientX, y: e.clientY });
          }}
        >
          <div className="tb-grid__rows" style={{ top: base - shift, width: '100%', minWidth: totalWidth }}>
            {items.map((it) => (it.kind === 'row' ? row(it) : group(it)))}
          </div>
          {loading && Array.from({ length: 12 }, (_, i) => (
            <div key={`sk${i}`} className="tb-grid__row tb-grid__row--skeleton" aria-hidden="true" style={{ top: i * height, height, width: '100%', minWidth: totalWidth }}>
              <div className="tb-cell tb-cell--frozen tb-cell--lead" style={{ left: 0, width: leadWidth }} />
              {primary && <div className="tb-cell tb-cell--frozen tb-cell--primary tb-cell--loading" style={{ left: narrow ? 0 : leadWidth, width: primary.width }} />}
              {spacer > 0 && <div style={{ flex: 'none', width: spacer }} />}
              {shown.map(({ c }) => <div key={c.field.id} className="tb-cell tb-cell--loading" style={{ width: c.width }} />)}
            </div>
          ))}
          {addRow && !empty && (
            <div className="tb-grid__add" role="row" aria-rowindex={rowCount + 1} style={{ top: layout.height - shift, height: addHeight, width: '100%', minWidth: totalWidth }}>
              <div role="gridcell" className="tb-grid__add-cell">{addRow}</div>
            </div>
          )}
        </div>
        {/* The add row and the empty state are rows too, so the grid owns only cells. */}
        {empty && (
          <div role="row" className="tb-grid__empty-cell">
            <div role="gridcell" className="tb-grid__empty" style={{ width: view.width || undefined }}>{empty}</div>
          </div>
        )}
        {empty && addRow && (
          <div className="tb-grid__add tb-grid__add--empty" role="row" aria-rowindex={rowCount} style={{ height: addHeight, width: '100%', minWidth: totalWidth }}>
            <div role="gridcell" className="tb-grid__add-cell">{addRow}</div>
          </div>
        )}
        <div role="row" aria-rowindex={rowCount} className="tb-grid__footer" style={{ width: '100%', minWidth: totalWidth }}>
          <div role="gridcell" className="tb-cell tb-cell--frozen tb-grid__count" style={{ left: 0, width: frozenWidth }}>{count}</div>
          {spacerCell}
          {shown.map(({ c }) => (
            <div key={c.field.id} role="gridcell" className={`tb-cell tb-cell--total${c === last ? ' tb-cell--last' : ''}`} style={{ width: c.width }}>{renderTotal(c)}</div>
          ))}
          <div className="tb-grid__filler" aria-hidden="true" />
        </div>
      </div>
      {overlay}
      {view.top > view.height && (
        <button
          type="button"
          className="tb-grid__top"
          aria-label="Scroll to top"
          title="Scroll to top"
          style={{ bottom: metrics.footer + 12, right: 20 }}
          onClick={() => el.current?.scrollTo({ top: 0 })}
        >
          <Icon name="arrowUp" size="sm" />
        </button>
      )}
      {totalWidth > view.width + view.left + 2 && (
        <div className="tb-grid__fade" aria-hidden="true">
          <span className="tb-grid__fade-arrow"><Icon name="chevronRight" size="sm" /></span>
        </div>
      )}
    </div>
  );
}

interface RowActions {
  menu: (v: number, anchor: HTMLElement) => void;
  select: (v: number, id: string) => void;
  open: (id: string) => void;
  tick: (v: number, id: string, shift: boolean) => void;
  drag: (e: PointerEvent<HTMLElement>, id: string) => void;
  /** The fill handle was pressed. */
  fill: () => void;
  keepFocus: () => void;
}

function highlight(text: string, q: string | undefined): ReactNode {
  if (!q) return text;
  const lower = text.toLowerCase();
  const needle = q.toLowerCase();
  const out: ReactNode[] = [];
  let from = 0;
  for (let at = lower.indexOf(needle); at >= 0; at = lower.indexOf(needle, at + needle.length)) {
    out.push(text.slice(from, at), <mark key={at}>{text.slice(at, at + needle.length)}</mark>);
    from = at + needle.length;
  }
  out.push(text.slice(from));
  return out;
}

interface RowProps {
  gridId: string;
  v: number;
  index: number;
  ariaRowIndex: number;
  top: number;
  height: number;
  width: number;
  leadWidth: number;
  primaryLeft: number;
  narrow: boolean;
  rec: TableRecord | undefined;
  columns: Column[];
  /** The scrolling columns shown, as [from, to), after a spacer standing in for those scrolled past. */
  from: number;
  to: number;
  spacer: number;
  ctx: CellContext;
  /** The selection's columns on this row, or -1 when it misses the row. */
  selLeft: number;
  selRight: number;
  /** The selection's focus cell, when it's on this row. */
  focusCol: number;
  many: boolean;
  /** Each column's tint ('filter', 'sort' or ''), joined with '|'. */
  tints: string;
  /** The columns a fill drag covers on this row, or -1. */
  fillLeft: number;
  fillRight: number;
  /** The column showing the fill handle on this row, or -1. */
  handleCol: number;
  editingCol: number;
  renderEditor?: (cell: Cell) => ReactNode;
  tickMode: boolean;
  ticked: boolean;
  canSelect: boolean;
  hasOpen: boolean;
  openRecordId?: string | null;
  snippet?: string;
  searchQuery?: string;
  actions: RowActions;
  /** Its lead checkbox drags it (#27). */
  movable: boolean;
  lifted: boolean;
  /** A dragged row would drop on this side of it. */
  dropSide?: 'before' | 'after';
}

/** One row. Only a change to its own props renders it again, so scrolling renders just the rows coming into view. */
const Row = memo(function Row(p: RowProps) {
  const { gridId, v, index, rec, columns, ctx, editingCol, actions } = p;
  const tints = p.tints.split('|');
  const visibleText = rec ? [
    String(rec.fields[columns[0]?.field.id] ?? ''),
    ...columns.flatMap((c) => c.field.type === 'attachment' ? attachmentsOf(rec.fields[c.field.id]).map((file) => file.name) : []),
  ] : [];
  const matchLabel = rec ? searchMatchLabel(visibleText, p.searchQuery, !!p.snippet) : null;
  const cell = (c: Column, col: number) => {
    const inRange = col >= p.selLeft && col <= p.selRight;
    const isEditing = col === editingCol;
    const className = [
      'tb-cell',
      col === columns.length - 1 && 'tb-cell--last',
      col === 0 && 'tb-cell--frozen tb-cell--primary',
      (c.field.type === 'number' || c.field.type === 'currency') && 'tb-cell--number',
      p.many && inRange && 'tb-cell--in-range',
      col === p.focusCol && 'tb-cell--selected',
      isEditing && 'tb-cell--editing',
      !rec && 'tb-cell--loading',
      tints[col] && `tb-cell--tint-${tints[col]}`,
      col >= p.fillLeft && col <= p.fillRight && 'tb-cell--fill',
    ].filter(Boolean).join(' ');
    const style: CSSProperties = col === 0 ? { left: p.primaryLeft, width: c.width } : { width: c.width };
    const content = isEditing ? p.renderEditor?.({ v, col }) : rec && !c.field.broken && <CellContent field={c.field} value={rec.fields[c.field.id]} ctx={ctx} />;
    return (
      <div key={c.field.id} id={`${gridId}-${v}-${col}`} role="gridcell" aria-colindex={col + 1} aria-selected={inRange} data-col={col} className={className} style={style}>
        {col === 0 && (p.snippet || matchLabel) ? (
          <div className="tb-cell__stack">
            {content}
            <span className={`tb-cell__snippet${p.snippet ? '' : ' tb-cell__snippet--reason'}`}>
              <span className="tb-cell__snippet-label">{p.snippet ? 'in file text' : matchLabel}</span>
              {p.snippet ? highlight(p.snippet, p.searchQuery) : null}
            </span>
          </div>
        ) : content}
        {col === 0 && !isEditing && rec && p.hasOpen && (
          <button type="button" className="tb-cell__open" tabIndex={-1} aria-label="Open record" onPointerDown={(e) => e.stopPropagation()} onClick={(e) => { e.stopPropagation(); actions.open(rec.id); }}>
            <Icon name="expand" size="xs" />
          </button>
        )}
        {col === p.handleCol && (
          <span
            className="tb-fill-handle"
            title="Drag down to fill"
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.preventDefault();
              e.stopPropagation();
              actions.fill();
            }}
          />
        )}
      </div>
    );
  };
  const shown = [];
  for (let col = p.from; col < p.to; col++) shown.push(cell(columns[col], col));
  return (
    <div
      role="row"
      aria-rowindex={p.ariaRowIndex}
      data-v={v}
      data-id={rec?.id}
      className={`tb-grid__row${rec?.id === p.openRecordId ? ' tb-grid__row--open' : ''}${p.ticked ? ' tb-grid__row--ticked' : ''}${p.selLeft >= 0 ? ' tb-grid__row--current' : ''}${p.lifted ? ' tb-grid__row--lifted' : ''}${p.dropSide ? ` tb-grid__row--drop-${p.dropSide}` : ''}`}
      style={{ top: p.top, height: p.height, width: '100%', minWidth: p.width }}
    >
      <div role="gridcell" className="tb-cell tb-cell--frozen tb-cell--lead" style={{ left: 0, width: p.leadWidth }} onFocus={actions.keepFocus}>
        {p.tickMode ? (
          <label className="tb-lead tb-lead--tick">
            {rec && (
              <input
                type="checkbox"
                className="tb-checkbox"
                tabIndex={-1}
                aria-label={`Select row ${index + 1}`}
                checked={p.ticked}
                onChange={() => {}}
                onClick={(e) => actions.tick(v, rec.id, e.shiftKey)}
              />
            )}
          </label>
        ) : (
          <button
            type="button"
            className={p.movable && rec ? 'tb-lead tb-lead--grab' : 'tb-lead'}
            tabIndex={-1}
            aria-label={`Select row ${index + 1}`}
            title={p.movable && rec ? 'Click to select, drag to move (or Alt+Up and Alt+Down)' : undefined}
            onClick={() => p.canSelect && rec && actions.select(v, rec.id)}
            onPointerDown={p.movable && rec ? (e) => actions.drag(e, rec.id) : undefined}
          >
            <span className="tb-lead__number" aria-hidden="true">{index + 1}</span>
            <span className="tb-lead__box" aria-hidden="true" />
          </button>
        )}
      </div>
      {columns[0] && cell(columns[0], 0)}
      {p.spacer > 0 && <div style={{ flex: 'none', width: p.spacer }} />}
      {shown}
      <div className="tb-grid__filler" aria-hidden="true" />
    </div>
  );
}, (a, b) => {
  for (const key of Object.keys(a) as (keyof RowProps)[]) {
    if (key === 'ctx') {
      if (a.ctx.users !== b.ctx.users || a.ctx.titles !== b.ctx.titles || a.ctx.search !== b.ctx.search) return false;
    } else if (a[key] !== b[key]) return false;
  }
  return true;
});

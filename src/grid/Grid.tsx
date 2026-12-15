import { useEffect, useId, useMemo, useRef, useState } from 'react';
import type {
  AggFn, AggregateItem, AggregateRequest, AggregateResponse, CellValue, Field, GroupsRequest, GroupsResponse,
  TableSchema, UpdateFieldRequest, User, View, ViewConfig, Workspace,
} from '../../shared/types.ts';
import { parseTsv, parseValue, splitTitles, toTsv } from '../../shared/paste.ts';
import { api, ApiError, asApiError } from '../api.ts';
import { connection } from '../events.ts';
import { isDocumentLibrary } from '../documents/library.ts';
import { navigate, withRecord } from '../router.ts';
import { entry } from '../stores/history.ts';
import { currentList, useRecordList, type RecordScope } from '../stores/records.ts';
import { useStore } from '../stores/store.ts';
import { loadTable, moveInTable, updateViewConfig } from '../stores/tables.ts';
import { showToast } from '../stores/toasts.ts';
import { useFetch } from '../stores/useFetch.ts';
import { createRecords, deleteRecords, moveRecord, updateRecords, type Place, type Placement } from '../stores/writes.ts';
import { FieldDialogs, type Pending } from '../table/FieldDialogs.tsx';
import { FieldEditor } from '../table/FieldEditor.tsx';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Menu, type MenuItem } from '../ui/Menu.tsx';
import { NamePopover } from '../ui/NamePopover.tsx';
import { landing, rowsMovable, type Drop } from '../ui/reorder.ts';
import { useDebounced } from '../ui/useDebounced.ts';
import { useMedia } from '../ui/useMedia.ts';
import { MOD } from '../ui/keys.ts';
import { aggsFor, defaultFooter, FOOTER_NONE, footerFn, footerItems, footerLabel, formatTotal } from './aggregates.ts';
import { CellContent } from './Cell.tsx';
import { ADD_WIDTH, defaultWidth, gridColumns, isSortable, LEAD_WIDTH } from './columns.ts';
import { CellEditor, canEdit, type EditMove } from './editors/CellEditor.tsx';
import { findByTitles } from './editors/linkSearch.ts';
import { cellText, formatDate, sameValue, type CellContext } from './format.ts';
import { HeaderCell } from './HeaderCell.tsx';
import { computeLayout, gridDensity, gridMetrics } from './layout.ts';
import { prefs } from '../ui/prefs.ts';
import { TABLE_GLYPH } from '../ui/glyph/bits.ts';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { textScale } from '../ui/prefsModel.ts';
import { clampRange, MAX_RANGE_ROWS, planPaste, rectOf, sameCell, single, step, type Cell, type Range, type Rect } from './range.ts';
import { prefill } from './prefill.ts';
import { filteredFields } from './filterModel.ts';
import { FilterChips } from './toolbar/FilterChips.tsx';
import { SearchBox, ToolbarMore } from './toolbar/Toolbar.tsx';
import { ViewControl, type ControlRequest } from './toolbar/ViewControl.tsx';
import { SelectionBar } from './SelectionBar.tsx';
import { MAX_SELECTED, tick, tickedState } from './selection.ts';
import { Viewport, type Ticks, type ViewportHandle } from './Viewport.tsx';

type Pop =
  | { kind: 'column' | 'rename' | 'total'; anchor: HTMLElement; field: Field }
  | { kind: 'edit'; anchor: HTMLElement; field: Field | null }
  | { kind: 'row'; anchor: HTMLElement; at?: { x: number; y: number }; menu: RowMenu }
  | { kind: 'deleteRows'; ids: string[] }
  | null;

/**
 * What the row menu acts on, captured when it opens so a live change that
 * moves rows can't redirect it.
 */
interface RowMenu {
  id: string;
  /** Rows in the selected range it was opened on, or 1. */
  count: number;
  /** Their record IDs; null when there are too many to delete at once. */
  ids: Promise<string[] | null> | null;
}

/** An edit in progress, tied to its record so a live refresh can't move it to another row. */
interface Editing {
  id: string;
  field: string;
  typed: string | null;
}

const groupKey = (value: CellValue) => JSON.stringify(value);

const LEFT_OUT = 'Some pasted values were left out: they went past the last column, or past 1,000 rows.';

export function Grid({ schema, view, workspace, me, sheetOpen, openRecordId = null }: { schema: TableSchema; view: View; workspace: Workspace; me: User; sheetOpen: boolean; openRecordId?: string | null }) {
  const id = useId();
  const tableId = schema.table.id;
  const documentLibrary = isDocumentLibrary(schema, workspace);
  const { config } = view;
  const save = (patch: Partial<ViewConfig>) => updateViewConfig(tableId, view.id, patch);
  const viewport = useRef<ViewportHandle>(null);
  const creating = useRef(false);

  const [range, setRange] = useState<Range | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [resizing, setResizing] = useState<{ id: string; width: number } | null>(null);
  const [pop, setPop] = useState<Pop>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const [search, setSearch] = useState('');
  const searched = useDebounced(search.trim(), 200);
  const [controlRequest, setControlRequest] = useState<ControlRequest | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const searchInput = useRef<HTMLInputElement>(null);
  const narrow = useMedia('(max-width: 767px)');
  const narrowDocument = narrow && documentLibrary;
  // Ctrl+F or ⌘F (and "/" outside a text box) search this view's records.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const typing = (e.target as HTMLElement).closest?.('input, textarea, select, [contenteditable="true"]');
      const find = (e.metaKey || e.ctrlKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === 'f';
      const slash = e.key === '/' && !typing && !e.metaKey && !e.ctrlKey;
      if (!(find || slash) || document.querySelector('dialog[open]')) return;
      e.preventDefault();
      setSearchOpen(true);
      searchInput.current?.focus();
      searchInput.current?.select();
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, []);
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(() => new Set());
  // Selection mode: the ticked records, or null when not selecting.
  const [ticked, setTicked] = useState<ReadonlySet<string> | null>(null);
  // The row last ticked or unticked, where a shift-click's span starts.
  const tickFrom = useRef<number | null>(null);

  // Stable between renders, so a page of records arriving doesn't render every row again.
  const columns = useMemo(() => gridColumns(schema.fields, config, resizing, narrow, ticked !== null, documentLibrary), [schema.fields, config, resizing, narrow, ticked, documentLibrary]);
  const groupField = schema.fields.find((f) => f.id === config.group && isSortable(f)) ?? null;
  const where = config.filter ?? undefined;
  const searchParam = searched || undefined;
  const scope: RecordScope = {
    where,
    search: searchParam,
    sort: groupField ? [{ field: groupField.id, dir: 'asc' }, ...config.sort.filter((s) => s.field !== groupField.id)] : config.sort,
    // A hidden group field still loads, so Insert above or below can copy a row's group.
    fields: [
      ...columns.filter((c) => !c.field.broken).map((c) => c.field.id),
      ...(groupField && !columns.some((c) => c.field === groupField) ? [groupField.id] : []),
    ],
  };
  const scopeKey = JSON.stringify(scope);
  const filtered = useMemo(() => filteredFields(config.filter), [config.filter]);
  // What a paste compares against after its writes, to leave a selection the user has since changed.
  const latest = useRef({ range, scopeKey });
  latest.current = { range, scopeKey };
  const { list, cache, state } = useRecordList(tableId, scope);
  // The record sheet steps through this list.
  useEffect(() => {
    currentList.set(list);
    return () => {
      if (currentList.get() === list) currentList.set(null);
    };
  }, [list]);
  const revision = useStore(cache.revision);
  const live = useStore(connection);

  const groups = useFetch(groupField ? JSON.stringify([tableId, where, searchParam, groupField.id]) : null, () =>
    api<GroupsResponse>('POST', `/tables/${tableId}/records/groups`, { where, search: searchParam, field: groupField!.id } satisfies GroupsRequest),
  );
  // Each footer total, and where its answers start in the one aggregate request.
  const footer: { field: string; fn: AggFn; at: number; n: number }[] = [];
  const totalItems: AggregateItem[] = [];
  for (const c of columns) {
    const fn = c.field.primary || c.field.broken ? null : footerFn(c.field, config);
    if (!fn) continue;
    const items = footerItems(c.field, fn);
    footer.push({ field: c.field.id, fn, at: totalItems.length, n: items.length });
    totalItems.push(...items);
  }
  const totals = useFetch(totalItems.length > 0 ? JSON.stringify([tableId, where, searchParam, totalItems]) : null, () =>
    api<AggregateResponse>('POST', `/tables/${tableId}/records/aggregate`, { where, search: searchParam, items: totalItems } satisfies AggregateRequest),
  );
  // While filtered, the count reads "6 of 16 rows": the 16 is the table's own count.
  const primaryField = schema.fields.find((f) => f.primary);
  const narrowed = where !== undefined || searchParam !== undefined;
  const allRows = useFetch(narrowed && primaryField ? JSON.stringify([tableId, 'all']) : null, () =>
    api<AggregateResponse>('POST', `/tables/${tableId}/records/aggregate`, { items: [{ field: primaryField!.id, fn: 'count' }] } satisfies AggregateRequest),
  );

  // Records changed: group counts and footer totals are stale.
  const seenRevision = useRef(revision);
  useEffect(() => {
    if (revision === seenRevision.current) return;
    seenRevision.current = revision;
    groups.reload();
    totals.reload();
    allRows.reload();
  }, [revision]);

  const { textSize } = useStore(prefs);
  const metrics = useMemo(() => gridMetrics(textScale(textSize)), [textSize]);
  const rowHeight = metrics.rows[config.rowHeight];
  const groupList = groupField ? (groups.data?.groups ?? []) : null;
  const sizes = groupList
    ? groupList.map((g) => ({ count: g.count, collapsed: collapsed.has(groupKey(g.value)) }))
    : [{ count: state.total ?? 0, collapsed: false }];
  const sizesKey = JSON.stringify(sizes);
  const layout = useMemo(() => computeLayout(sizes, rowHeight, groupList !== null, metrics.group), [sizesKey, rowHeight, groupList !== null, metrics.group]);

  useEffect(() => {
    restore.current = lastFocus.current;
    setRange(null);
    setEditing(null);
  }, [scopeKey, collapsed]);
  useEffect(() => setRange((r) => (r ? clampRange(r, layout.rows, columns.length) : r)), [layout.rows, columns.length]);

  /** Enter in the search box: select the next cell (or previous, with Shift) whose text matches. */
  const [found, setFound] = useState<{ at: number; count: number } | null>(null);
  useEffect(() => setFound(null), [searchParam]);
  function jumpToMatch(back: boolean) {
    const q = searchParam?.toLowerCase();
    if (!q) return;
    // Matching cells among the loaded records, in reading order.
    const hits: { offset: number; col: number }[] = [];
    for (let offset = 0; offset < (state.total ?? 0); offset++) {
      const rec = list.recordAt(offset);
      if (!rec) continue;
      columns.forEach((c, col) => {
        if (!c.field.broken && cellText(c.field, rec.fields[c.field.id], ctx).toLowerCase().includes(q)) hits.push({ offset, col });
      });
    }
    if (hits.length === 0) return;
    // The first Enter after typing goes to the first match, as in Airtable; later ones step from the selection.
    const here = range && found ? layout.row(range.focus.v).offset * columns.length + range.focus.col : null;
    const key = (h: { offset: number; col: number }) => h.offset * columns.length + h.col;
    let i = back
      ? hits.findLastIndex((h) => here === null || key(h) < here)
      : hits.findIndex((h) => here === null || key(h) > here);
    if (i < 0) i = back ? hits.length - 1 : 0;
    const v = layout.visual(hits[i].offset);
    if (v === null) return;
    const cell = { v, col: hits[i].col };
    setRange(single(cell));
    viewport.current?.reveal(cell);
    setFound({ at: i + 1, count: hits.length });
  }

  // The record open in the sheet (from Ctrl+K, a link, or stepping through) is selected in the grid.
  const syncedRecord = useRef<string | null>(null);
  useEffect(() => {
    if (!openRecordId || syncedRecord.current === openRecordId || state.total === null) return;
    const offset = list.offsetOf(openRecordId);
    const v = offset === undefined ? null : layout.visual(offset);
    if (v === null || v === undefined) return;
    syncedRecord.current = openRecordId;
    const cell = { v, col: range && list.idAt(layout.row(range.focus.v).offset) === openRecordId ? range.focus.col : 0 };
    if (!(range && sameCell(range.focus, cell))) setRange(single(cell));
    viewport.current?.reveal(cell);
  }, [openRecordId, state, layout]);
  useEffect(() => {
    if (!openRecordId) syncedRecord.current = null;
  }, [openRecordId]);

  // Where the selection was, by record and field, so it survives a new search, filter or sort.
  const lastFocus = useRef<{ id: string; field: string } | null>(null);
  const restore = useRef<{ id: string; field: string } | null>(null);
  useEffect(() => {
    if (!range) return;
    const id = list.idAt(layout.row(range.focus.v).offset);
    const field = columns[range.focus.col]?.field.id;
    if (id && field) lastFocus.current = { id, field };
  }, [range]);
  useEffect(() => {
    const want = restore.current;
    if (!want || state.total === null) return;
    const offset = list.offsetOf(want.id);
    const col = columns.findIndex((c) => c.field.id === want.field);
    restore.current = null;
    const v = offset === undefined || col < 0 ? null : layout.visual(offset);
    if (v === null || v === undefined) return;
    setRange(single({ v, col }));
  }, [state, layout]);

  const editingCol = editing ? columns.findIndex((c) => c.field.id === editing.field) : -1;
  const editingOffset = editing ? list.offsetOf(editing.id) : undefined;
  const editingV = editingOffset === undefined ? null : layout.visual(editingOffset);
  const editingCell: Cell | null = editing && editingCol >= 0 && editingV !== null ? { v: editingV, col: editingCol } : null;
  // The record left the list or the field was hidden: the edit is over.
  useEffect(() => {
    if (editing && !editingCell) setEditing(null);
  });
  // The row menu's record left the list: the menu is about nothing now.
  useEffect(() => {
    if (pop?.kind === 'row' && list.offsetOf(pop.menu.id) === undefined) setPop(null);
  });
  // A closed row menu or delete dialog leaves focus on nothing (its item, or the anchor row, is gone): give it to the grid.
  const lastPop = useRef(pop);
  useEffect(() => {
    const was = lastPop.current?.kind;
    lastPop.current = pop;
    if (pop === null && (was === 'row' || was === 'deleteRows') && (!document.activeElement || document.activeElement === document.body)) {
      viewport.current?.focus();
    }
  }, [pop]);

  const ctx: CellContext = { users: workspace.users, titles: cache.titles, search: searchParam };
  const projectTables = workspace.tables.filter((t) => t.projectId === schema.table.projectId);
  const error = state.error ?? groups.error;
  const warning = state.warning;
  const empty =
    state.total !== 0 ? null
    : searchParam ? <EmptyState glyph="000010000" title={`No records match “${searchParam}”`} action={{ label: 'Clear search', onClick: () => setSearch('') }} />
    : where ? <EmptyState glyph="101010101" title="No rows match these filters" action={{ label: 'Clear filters', onClick: () => save({ filter: null }) }} />
    : <EmptyState glyph={TABLE_GLYPH} title="No records yet" body={documentLibrary ? 'Drop files here or use Upload files.' : 'Add one with the + button.'} />;

  /**
   * Record IDs of visual rows top..bottom: at once when loaded, else after loading their pages.
   * Null, after a toast saying why, when there are too many rows or some didn't load.
   */
  function rowIds(top: number, bottom: number, verb: string): string[] | null | Promise<string[] | null> {
    if (bottom - top + 1 > MAX_RANGE_ROWS) {
      showToast(`Couldn't ${verb}: select at most ${MAX_RANGE_ROWS.toLocaleString()} rows.`);
      return null;
    }
    const toast = (ids: string[] | null) => {
      if (!ids) showToast(`Couldn't ${verb}: some rows didn't load.`);
      return ids;
    };
    const ids = loadIds(top, bottom);
    return ids instanceof Promise ? ids.then(toast) : toast(ids);
  }

  /** Record IDs of visual rows top..bottom, as rowIds but quietly: null when some didn't load. */
  function loadIds(top: number, bottom: number): string[] | null | Promise<string[] | null> {
    const offsets: number[] = [];
    for (let v = top; v <= bottom; v++) offsets.push(layout.row(v).offset);
    const read = () => {
      const ids = offsets.map((o) => list.idAt(o)).filter((rid): rid is string => rid !== undefined);
      return ids.length === offsets.length ? ids : null;
    };
    if (offsets.every((o) => list.idAt(o) !== undefined)) return read();
    return list.fetchPages(new Set(offsets.map((o) => Math.floor(o / list.pageSize)))).then(read);
  }

  function startEdit(cell: Cell, typed: string | null) {
    const field = columns[cell.col]?.field;
    const rec = list.recordAt(layout.row(cell.v).offset);
    if (!field || !rec || field.broken) return;
    if (field.type === 'checkbox') {
      if (typed === null || typed === ' ') {
        void updateRecords(tableId, [{ id: rec.id, fields: { [field.id]: rec.fields[field.id] !== true } }]);
      }
      return;
    }
    if (!canEdit(field)) return;
    setRange(single(cell));
    setEditing({ id: rec.id, field: field.id, typed });
  }

  function commitEdit(value: CellValue, move: EditMove, titles?: Record<string, string | null>) {
    const e = editing;
    if (!e) return;
    setEditing(null);
    if (titles) cache.merge([], titles);
    const rec = cache.get(e.id);
    if (rec && !sameValue(rec.fields[e.field], value)) {
      void updateRecords(tableId, [{ id: e.id, fields: { [e.field]: value } }]);
    }
    if (move === null) return;
    if (editingCell && move !== 'stay') {
      const next = step(editingCell, move, layout.rows, columns.length);
      setRange(single(next));
      viewport.current?.reveal(next);
    }
    viewport.current?.focus();
  }

  function cancelEdit() {
    setEditing(null);
    viewport.current?.focus();
  }

  function copyRange() {
    if (!range) return;
    const rect = rectOf(range);
    const cols = columns.slice(rect.left, rect.right + 1);
    const write = (ids: string[]) => {
      const rows = ids.map((rid) => {
        const rec = cache.get(rid);
        return cols.map((c) => (rec && !c.field.broken ? cellText(c.field, rec.fields[c.field.id], ctx) : ''));
      });
      void copyText(toTsv(rows)).then((ok) => {
        if (!ok) showToast("Couldn't copy: the browser blocked the clipboard.");
      });
    };
    const ids = rowIds(rect.top, rect.bottom, 'copy');
    if (ids instanceof Promise) void ids.then((loaded) => loaded && write(loaded));
    else if (ids) write(ids);
  }

  async function clearRange() {
    if (!range) return;
    const rect = rectOf(range);
    const fields = columns.slice(rect.left, rect.right + 1).map((c) => c.field).filter((f) => !f.broken);
    if (fields.length === 0) return;
    const cleared: Record<string, CellValue> = Object.fromEntries(fields.map((f) => [f.id, f.type === 'checkbox' ? false : null]));
    const ids = await rowIds(rect.top, rect.bottom, 'clear');
    if (!ids) return;
    const updates = ids
      .filter((rid) => fields.some((f) => !sameValue(cache.get(rid)?.fields[f.id], cleared[f.id])))
      .map((rid) => ({ id: rid, fields: cleared }));
    await updateRecords(tableId, updates, { undo: entry('clear') });
  }

  /** The fill handle: repeat the source rows down through `to`. */
  async function fillDown(from: Rect, to: Rect) {
    const cols = columns.slice(from.left, from.right + 1);
    const ids = await rowIds(from.top, from.bottom, 'fill');
    if (!ids) return;
    const source = ids.map((rid) => {
      const rec = cache.get(rid);
      return cols.map((c) => (rec && !c.field.broken ? cellText(c.field, rec.fields[c.field.id], ctx) : ''));
    });
    const rows = Array.from({ length: to.bottom - to.top + 1 }, (_, i) => source[i % source.length]);
    await paste(toTsv(rows), to);
    setRange({ anchor: { v: from.top, col: from.left }, focus: { v: to.bottom, col: from.right } });
  }

  async function paste(text: string, at?: Rect) {
    if (editing || state.total === null) return;
    // An empty grid pastes at its first cell, which can't be selected yet.
    const target = at ? at : range ? rectOf(range) : layout.rows === 0 ? { top: 0, bottom: 0, left: 0, right: 0 } : null;
    if (!target) return;
    const clip = parseTsv(text);
    if (clip.length === 0) return;
    const plan = planPaste(target, clip, layout.rows, columns.length, groupField === null);
    const width = plan.rows[0]?.length ?? 0;
    if (plan.rows.length === 0 || width === 0) {
      if (plan.clipped) showToast(LEFT_OUT);
      return;
    }
    const fields = columns.slice(plan.left, plan.left + width).map((c) => c.field);
    const existing = plan.rows.length - plan.newRows;

    const [ids, linkIds] = await Promise.all([
      existing > 0 ? rowIds(plan.top, plan.top + existing - 1, 'paste') : [],
      lookUpLinks(fields, plan.rows).catch((e: unknown) => asApiError(e)),
    ]);
    if (linkIds instanceof ApiError) {
      showToast(`Couldn't paste: the linked records didn't load. ${linkIds.message}`);
      return;
    }
    if (!ids) return;

    const misfits = new Map<Field, number>();
    const rows = plan.rows.map((row) => {
      const values: Record<string, CellValue> = {};
      const blank = new Set<string>();
      const unfit = new Set<string>();
      row.forEach((raw, j) => {
        const field = fields[j];
        if (raw === null || field.broken) return;
        if (raw.trim() === '') blank.add(field.id);
        const parsed = parseValue(field, raw, { users: workspace.users, linkIds: linkIds.get(field.id) });
        if (parsed.ok) values[field.id] = parsed.value;
        else {
          misfits.set(field, (misfits.get(field) ?? 0) + 1);
          unfit.add(field.id);
        }
      });
      return { values, blank, unfit };
    });

    const pasted = (bottom: number): Range => ({
      anchor: { v: plan.top, col: plan.left },
      focus: { v: bottom, col: plan.left + width - 1 },
    });
    const selected = existing > 0 ? pasted(plan.top + existing - 1) : range;
    if (selected !== range) setRange(selected);
    const updates = ids
      .map((rid, i) => ({ id: rid, fields: rows[i].values }))
      .filter((u) => Object.entries(u.fields).some(([f, v]) => !sameValue(cache.get(u.id)?.fields[f], v)));
    // The edits and new rows undo together.
    const undo = entry('paste');
    await updateRecords(tableId, updates, { undo });

    if (plan.newRows > 0) {
      // A blank pasted cell is left out, so the record gets the field's default or the view's prefill.
      const base = prefill(config.filter, schema.fields, me.id);
      const creates = rows.slice(existing).map(({ values, blank, unfit }) => {
        const fields: Record<string, CellValue> = { ...base, ...Object.fromEntries(Object.entries(values).filter(([f]) => !blank.has(f))) };
        // A cell that didn't fit is sent as empty, unless the view prefills its field.
        for (const f of unfit) if (!(f in base)) fields[f] = null;
        return { fields };
      });
      // At the list's end once they're written: the updates may have hidden some rows.
      const created = await createRecords(tableId, creates, {}, { list, offset: () => list.store.get().total ?? 0 }, { undo });
      // Select through the new rows that showed up (some may be refused or hidden by the filter),
      // unless the user has moved on since the paste began.
      const offsets = (created ?? []).map((r) => list.offsetOf(r.id)).filter((o): o is number => o !== undefined);
      if (offsets.length > 0 && latest.current.range === selected && latest.current.scopeKey === scopeKey) {
        setRange(pasted(Math.max(...offsets)));
      }
    }
    if (misfits.size > 0) showToast(misfitMessage(misfits));
    if (plan.clipped) showToast(LEFT_OUT);
  }

  /** Record IDs for the link titles in a paste: one query per link field. Rejects when a lookup fails. */
  async function lookUpLinks(fields: Field[], rows: (string | null)[][]): Promise<Map<string, ReadonlyMap<string, string>>> {
    const out = new Map<string, ReadonlyMap<string, string>>();
    await Promise.all(
      fields.map(async (field, j) => {
        if (field.type !== 'link' || field.broken || !field.options.linkTableId) return;
        const titles = [...new Set(rows.flatMap((r) => (r[j] ? splitTitles(r[j]!) : [])))];
        if (titles.length === 0) return;
        out.set(field.id, await findByTitles(field.options.linkTableId, titles));
      }),
    );
    return out;
  }

  /**
   * Creates a record with the filter's values: at the end, or above or below a
   * record, and opens it in the sheet. In an ungrouped grid its row is selected too.
   */
  async function newRecord(at?: { id: string; where: 'above' | 'below' }) {
    if (creating.current) return;
    const fields = prefill(config.filter, schema.fields, me.id);
    let placement: Placement = {};
    // Grouped, the list and group counts refresh instead of placing the record.
    const place: Place = { list };
    if (at) {
      const rec = cache.get(at.id);
      if (!rec || list.offsetOf(at.id) === undefined) return;
      placement = at.where === 'above' ? { before: at.id } : { after: at.id };
      if (!groupField) {
        place.offset = () => {
          const o = list.offsetOf(at.id);
          return o === undefined ? undefined : at.where === 'above' ? o : o + 1;
        };
      }
      // In a grouped grid, land in the same group as the row.
      if (groupField) fields[groupField.id] = rec.fields[groupField.id] ?? (groupField.type === 'checkbox' ? false : null);
    } else if (!groupField) {
      place.offset = () => list.store.get().total ?? undefined;
    }
    creating.current = true;
    let created;
    try {
      // Load the last page first, so a record added at the end has a loaded page to go into.
      const total = list.store.get().total;
      if (!at && !groupField && total) await list.fetchPages([Math.floor((total - 1) / list.pageSize)]);
      created = await createRecords(tableId, [{ fields }], placement, place);
    } finally {
      creating.current = false;
    }
    if (!created) return;
    const rid = created[0].id;
    // Ungrouped, a row's visual index is its offset (this render's layout predates the new row).
    const v = groupField ? undefined : list.offsetOf(rid);
    if (v !== undefined) {
      const cell = { v, col: 0 };
      setRange(single(cell));
      viewport.current?.reveal(cell);
      viewport.current?.focus();
    }
    navigate(withRecord(rid));
  }

  /** Opens the row menu on visual row `v`, over the selected range if `v` is in it. */
  function openRowMenu(v: number, anchor: HTMLElement, at?: { x: number; y: number }) {
    const rec = list.recordAt(layout.row(v).offset);
    if (!rec) return; // its page hasn't loaded
    const rect = range ? rectOf(range) : null;
    const span = rect && v >= rect.top && v <= rect.bottom ? rect : { top: v, bottom: v };
    const count = span.bottom - span.top + 1;
    const ids = count === 1 ? Promise.resolve([rec.id]) : count > MAX_RANGE_ROWS ? null : Promise.resolve(loadIds(span.top, span.bottom));
    setPop({ kind: 'row', anchor, at, menu: { id: rec.id, count, ids } });
  }

  /** Deletes the menu's rows: one at once, several after a confirmation. */
  async function deleteRows(menu: RowMenu) {
    const ids = await menu.ids;
    if (!ids) return showToast("Couldn't delete: some rows didn't load.");
    // One rule everywhere: a delete asks first, whether it removes one record or many.
    setPop({ kind: 'deleteRows', ids });
  }

  function rowItems(menu: RowMenu): MenuItem[] {
    const { id, count } = menu;
    const here = () => list.offsetOf(id) !== undefined;
    const items: MenuItem[] = [
      { label: 'Open record', icon: 'expand', hint: 'Space', onSelect: () => here() && navigate(withRecord(id)) },
      { label: 'Copy', icon: 'copy', hint: `${MOD}C`, onSelect: copyRange },
      { label: 'Clear cells', icon: 'eraser', hint: 'Del', onSelect: () => void clearRange() },
    ];
    // A sorted view puts new records where the sort says, not beside a row.
    if (config.sort.length === 0) {
      items.push(
        { label: 'Insert above', icon: 'insertAbove', divider: true, onSelect: () => void newRecord({ id, where: 'above' }) },
        { label: 'Insert below', icon: 'insertBelow', onSelect: () => void newRecord({ id, where: 'below' }) },
      );
    }
    items.push({ label: count > 1 ? `Select ${count.toLocaleString()} records…` : 'Select records…', icon: 'typeCheckbox', divider: config.sort.length > 0, onSelect: () => void startSelecting(menu) });
    items.push(
      menu.ids === null
        ? { label: `Delete at most ${MAX_RANGE_ROWS.toLocaleString()} records at once`, icon: 'trash', danger: true, disabled: true, onSelect: () => {} }
        : { label: count > 1 ? `Delete ${count.toLocaleString()} records` : 'Delete record', icon: 'trash', danger: true, onSelect: () => void (here() && deleteRows(menu)) },
    );
    return items;
  }

  // Rows move only in the table's own order: a sort or grouping would put a dropped row straight back (#27).
  const rowsMove = rowsMovable(config, groupField !== null);

  /** Alt+Up or Alt+Down on a selected row. */
  function moveRowBy(v: number, delta: -1 | 1): boolean {
    const rid = list.idAt(v);
    const next = list.idAt(v + delta);
    if (!rid || !next) return false;
    void moveRecord(tableId, rid, { from: list, to: list, offset: v + delta, placement: delta < 0 ? { before: next } : { after: next } });
    return true;
  }

  /** A row dragged by its number. */
  function dropRow(rid: string, drop: Drop) {
    const from = list.offsetOf(rid);
    const anchor = list.offsetOf(drop.marker.id);
    if (from === undefined || anchor === undefined) return;
    setRange(null);
    void moveRecord(tableId, rid, { from: list, to: list, offset: landing(from, anchor, drop.marker.side), placement: drop.body });
  }

  /** Selection mode, starting with the menu's rows ticked. */
  async function startSelecting(menu: RowMenu) {
    const ids = (await menu.ids) ?? [menu.id];
    tickFrom.current = null;
    setRange(null);
    setTicked(tick(new Set(), ids, true).next);
  }

  async function tickRow(v: number, rid: string, shift: boolean) {
    if (!ticked) return;
    const on = !ticked.has(rid);
    let ids: string[] | null = [rid];
    if (shift && tickFrom.current !== null && tickFrom.current < layout.rows) {
      ids = await rowIds(Math.min(v, tickFrom.current), Math.max(v, tickFrom.current), 'select');
      if (!ids) return;
    }
    tickFrom.current = v;
    setTicked((prev) => {
      if (!prev) return prev;
      const { next, capped } = tick(prev, ids, on);
      if (capped) showToast(`Select at most ${MAX_SELECTED.toLocaleString()} records.`);
      return next;
    });
  }

  async function tickAll() {
    const total = state.total;
    if (!ticked || total === null) return;
    if (tickedState(ticked.size, total) === 'all' || total > MAX_SELECTED) return setTicked(new Set());
    const offsets = Array.from({ length: total }, (_, i) => i);
    await list.fetchPages(new Set(offsets.map((o) => Math.floor(o / list.pageSize))));
    const ids = offsets.map((o) => list.idAt(o)).filter((rid): rid is string => rid !== undefined);
    if (ids.length < total) showToast("Couldn't select all: some rows didn't load.");
    setTicked((prev) => (prev ? tick(prev, ids, true).next : prev));
  }

  /** The ticked records that still exist: some may have been deleted since they were ticked. */
  async function tickedIds(): Promise<string[]> {
    const ids = [...(ticked ?? [])];
    const found: string[] = [];
    for (let i = 0; i < ids.length; i += 500) {
      const chunk = ids.slice(i, i + 500);
      const res = await cache.query({ where: { id: { in: chunk } }, fields: [], limit: 500 });
      found.push(...res.records.map((r) => r.id));
    }
    return found;
  }

  async function bulkEdit(field: Field, value: CellValue) {
    let ids;
    try {
      ids = await tickedIds();
    } catch (e) {
      return showToast(asApiError(e).message);
    }
    setTicked(new Set(ids));
    await updateRecords(tableId, ids.map((rid) => ({ id: rid, fields: { [field.id]: value } })), { undo: entry('bulk edit') });
  }

  async function bulkDelete() {
    let ids;
    try {
      ids = await tickedIds();
    } catch (e) {
      return showToast(asApiError(e).message);
    }
    if (ids.length === 0) return setTicked(new Set());
    setPop({ kind: 'deleteRows', ids });
  }

  // Esc leaves selection mode, unless a popover, dialog or field has it.
  useEffect(() => {
    if (!ticked) return;
    function onKeyDown(e: KeyboardEvent) {
      if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector('.tb-popover, dialog[open], .tb-sheet')) return;
      if ((e.target as HTMLElement).closest?.('input:not([type="checkbox"]), textarea, select')) return;
      setTicked(null);
    }
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, [ticked !== null]);

  const ticks: Ticks | undefined = ticked
    ? {
        has: (rid) => ticked.has(rid),
        all: tickedState(ticked.size, state.total),
        allDisabled: state.total === null || state.total > MAX_SELECTED,
        onTick: (v, rid, shift) => void tickRow(v, rid, shift),
        onTickAll: () => void tickAll(),
      }
    : undefined;

  function columnItems(field: Field, anchor: HTMLElement): MenuItem[] {
    const items: MenuItem[] = [];
    if (!field.broken) items.push({ label: 'Rename field', icon: 'typeText', onSelect: () => setPop({ kind: 'rename', anchor, field }) });
    items.push({ label: 'Edit field', icon: 'pencil', onSelect: () => setPop({ kind: 'edit', anchor, field }) });
    if (isSortable(field)) {
      items.push(
        { label: 'Sort ascending', icon: 'arrowUp', divider: true, onSelect: () => save({ sort: [{ field: field.id, dir: 'asc' }] }) },
        { label: 'Sort descending', icon: 'arrowDown', onSelect: () => save({ sort: [{ field: field.id, dir: 'desc' }] }) },
      );
    }
    if (!field.broken) {
      items.push({ label: 'Filter by this field', icon: 'filter', divider: !isSortable(field), onSelect: () => setControlRequest({ section: 'filter', field: field.id, nonce: Date.now() }) });
    }
    if (!field.primary) {
      items.push(
        { label: 'Hide field', icon: 'eyeOff', onSelect: () => save({ hidden: [...config.hidden, field.id] }) },
        { label: 'Delete field', icon: 'trash', danger: true, onSelect: () => setPending({ kind: 'delete', field }) },
      );
    }
    return items;
  }

  function toggleGroup(value: CellValue) {
    const key = groupKey(value);
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  }

  function totalMenu(field: Field): MenuItem[] {
    const { [field.id]: _, ...rest } = config.footer;
    // "None" on a column that totals by default has to be stored, or the default comes back.
    const none = defaultFooter(field) ? { ...config.footer, [field.id]: FOOTER_NONE } : rest;
    return [
      { label: 'None', onSelect: () => save({ footer: none }) },
      ...aggsFor(field.type).map((fn) => ({ label: footerLabel(field, fn), onSelect: () => save({ footer: { ...config.footer, [field.id]: fn } }) })),
    ];
  }

  const matches = { shown: state.total, total: !narrowed ? state.total : (allRows.data?.values[0] as number | undefined) ?? null };
  // One toolbar row: view controls, search, and a new record.
  const controls = (
    <>
      <ViewControl fields={schema.fields} users={workspace.users} config={config} onChange={save} request={controlRequest} matches={matches} />
      <SearchBox
        search={search}
        onSearch={setSearch}
        onFocus={() => setRange(null)}
        autoFocus={searchOpen && !search}
        onBlur={() => setSearchOpen(false)}
        inputRef={searchInput}
        status={found ? `${found.at} of ${found.count} matches` : searchParam && state.total !== null ? (state.total === 1 ? '1 record' : `${state.total.toLocaleString()} records`) : null}
        onFind={jumpToMatch}
        onLeave={() => {
          setSearchOpen(false);
          viewport.current?.focus();
        }}
      />
      <button type="button" className={`tb-icon-btn${documentLibrary ? ' tb-header__new--document' : ' tb-icon-btn--accent'}`} aria-label="New record" title="New record" onClick={() => void newRecord()}>
        <Icon name="plus" size="md" />
      </button>
      <ToolbarMore
        label="More grid controls"
        items={[
          { label: 'Group…', onSelect: () => setControlRequest({ section: 'group', nonce: Date.now() }) },
          { label: 'Display…', onSelect: () => setControlRequest({ section: 'fields', nonce: Date.now() }) },
        ]}
      />
    </>
  );

  return (
    <>
      {ticked ? (
        <SelectionBar
          count={ticked.size}
          fields={columns.map((c) => c.field).filter(canEdit)}
          ctx={ctx}
          onApply={bulkEdit}
          onDelete={() => void bulkDelete()}
          onCancel={() => setTicked(null)}
        />
      ) : null}
      <FilterChips fields={schema.fields} config={config} ctx={ctx} onChange={save} onEdit={() => setControlRequest({ section: 'filter', nonce: Date.now() })} />
      <div className={`tb-toolbar tb-grid-toolbar${sheetOpen ? ' tb-toolbar--sheet' : ''}`}>
        {controls}
      </div>
      {warning && <div className="tb-grid__warning" role="status">{warning}</div>}
      {error ? (
        <div className="tb-grid__error" role="alert">
          <p>{error.message}</p>
          <button type="button" className="tb-btn tb-btn--sm" onClick={() => { list.retry(); groups.reload(); }}>Try again</button>
        </div>
      ) : (
        <Viewport
          ref={viewport}
          id={id}
          columns={columns}
          layout={layout}
          rowHeight={gridDensity(narrowDocument ? 'medium' : config.rowHeight, !!searchParam, Object.keys(state.snippets).length > 0)}
          metrics={metrics}
          state={state}
          list={list}
          ctx={ctx}
          range={range}
          onRange={(next) => {
            // The two selections are modes, not layers: picking a cell ends a tick selection, and the row menu's
            // Select ends the cell range. Otherwise the ring and the floating bar show at once.
            if (next !== null && ticked) setTicked(null);
            setRange(next);
          }}
          editing={editingCell}
          renderEditor={(cell) => {
            const field = columns[cell.col].field;
            const rec = editing ? cache.get(editing.id) : undefined;
            return (
              <CellEditor
                key={`${editing?.id}:${field.id}`}
                field={field}
                value={rec?.fields[field.id] ?? null}
                ctx={ctx}
                typed={editing?.typed ?? null}
                onCommit={commitEdit}
                onCancel={cancelEdit}
              />
            );
          }}
          onEdit={startEdit}
          onClear={() => void clearRange()}
          onCopy={copyRange}
          onPasteText={(text) => void paste(text)}
          onFill={(from, to) => void fillDown(from, to)}
          onRowMenu={openRowMenu}
          onSelectRow={(_, rid) => void startSelecting({ id: rid, count: 1, ids: Promise.resolve([rid]) })}
          onOpenRecord={(rid) => navigate(withRecord(rid))}
          resetKey={scopeKey}
          sheetOpen={sheetOpen}
          openRecordId={openRecordId}
          snippets={state.snippets}
          searchQuery={searchParam}
          ticks={ticks}
          onMoveRow={rowsMove ? moveRowBy : undefined}
          onDropRow={rowsMove ? dropRow : undefined}
          onMoveColumn={(fieldId, body) => void moveInTable(tableId, 'field', fieldId, body)}
          sortOf={(fieldId) => config.sort.find((s) => s.field === fieldId)?.dir ?? null}
          tint={(fieldId) => (filtered.has(fieldId) ? 'filter' : config.sort.some((s) => s.field === fieldId) ? 'sort' : null)}
          onHeaderMenu={(col, anchor) => setPop({ kind: 'column', anchor, field: columns[col].field })}
          renderHeader={(col) => (
            <HeaderCell
              col={col}
              sort={config.sort.find((s) => s.field === col.field.id)?.dir ?? null}
              filtered={filtered.has(col.field.id)}
              open={pop?.kind === 'column' && pop.field.id === col.field.id}
              onOpen={(anchor) => setPop({ kind: 'column', anchor, field: col.field })}
              onResize={(width, done) => {
                if (!done) return setResizing({ id: col.field.id, width });
                setResizing(null);
                if (width !== (config.widths[col.field.id] ?? defaultWidth(col.field, documentLibrary))) {
                  save({ widths: { ...config.widths, [col.field.id]: width } });
                }
              }}
            />
          )}
          renderGroup={(g) => {
            const group = groupList![g];
            const shut = collapsed.has(groupKey(group.value));
            return (
              <button type="button" className="tb-grid__group-toggle" aria-expanded={!shut} aria-label={shut ? 'Show these records' : 'Hide these records'} onClick={() => toggleGroup(group.value)}>
                <Icon name={shut ? 'chevronRight' : 'chevron'} size="sm" />
                <GroupValue field={groupField!} value={group.value} ctx={{ users: workspace.users, titles: groups.data?.titles ?? {} }} />
                <span className="tb-grid__group-count">{group.count.toLocaleString()}</span>
              </button>
            );
          }}
          renderTotal={(col) => {
            if (col.field.broken) return null;
            const total = footer.find((t) => t.field === col.field.id);
            const fn = total?.fn;
            const values = total && totals.data ? totals.data.values.slice(total.at, total.at + total.n) : undefined;
            return (
              <button type="button" className="tb-total" aria-label={`Summarize ${col.field.name}`} onClick={(e) => setPop({ kind: 'total', anchor: e.currentTarget, field: col.field })} onContextMenu={(e) => { e.preventDefault(); setPop({ kind: 'total', anchor: e.currentTarget, field: col.field }); }}>
                {fn ? (
                  <>
                    <span>{footerLabel(col.field, fn)}</span>
                    <span className="tb-total__value">{values === undefined ? '…' : formatTotal(col.field, fn, values)}</span>
                  </>
                ) : (
                  <span className="tb-total__hint">Summarize</span>
                )}
              </button>
            );
          }}
          addField={
            <button type="button" className="tb-icon-btn" aria-label="Add field" title="Add a field" onClick={(e) => setPop({ kind: 'edit', anchor: e.currentTarget, field: null })} onContextMenu={(e) => { e.preventDefault(); setPop({ kind: 'edit', anchor: e.currentTarget, field: null }); }}>
              <Icon name="plus" size="sm" />
            </button>
          }
          addRow={
            state.total === null || (groupField && !groups.data) ? undefined : (
              <button type="button" className="tb-grid__add-btn" onClick={() => void newRecord()}>
                <Icon name="plus" size="sm" />
                New record
              </button>
            )
          }
          count={
            live === 'reconnecting' ? 'Reconnecting…'
            : state.total === null ? ''
            : rowCount(state.total, narrowed ? allRows.data?.values[0] : undefined)
          }
          empty={empty}
          overlay={schema.fields.length === 1 && !ticked && state.total !== null && state.total <= 5 && (
            <aside className="tb-starter" aria-label="Getting started" style={{ top: metrics.header + 16, left: LEAD_WIDTH + (columns[0]?.width ?? 0) + ADD_WIDTH + 24 }}>
              <p className="tb-starter__title">Set up {schema.table.name}</p>
              <ol>
                <li>Add fields for your columns, like Status, Owner or Due date.</li>
                <li>Type into a cell, or paste rows from a spreadsheet with {MOD}V.</li>
                <li>Press Space on a row to open the whole record.</li>
              </ol>
              <button type="button" className="tb-btn tb-btn--sm tb-btn--primary" onClick={(e) => setPop({ kind: 'edit', anchor: e.currentTarget, field: null })}>
                <Icon name="plus" size="sm" />
                Add a field
              </button>
            </aside>
          )}
          loading={state.total === null}
        />
      )}

      {pop?.kind === 'column' && (
        <Menu anchor={pop.anchor} label={`${pop.field.name} actions`} items={columnItems(pop.field, pop.anchor)} onClose={() => setPop(null)} />
      )}
      {pop?.kind === 'total' && (
        <Menu anchor={pop.anchor} label={`Summarize ${pop.field.name}`} items={totalMenu(pop.field)} onClose={() => setPop(null)} />
      )}
      {pop?.kind === 'row' && (
        <Menu anchor={pop.anchor} at={pop.at} label="Record actions" items={rowItems(pop.menu)} onClose={() => setPop(null)} />
      )}
      {pop?.kind === 'deleteRows' && (
        <ConfirmDialog
          title={pop.ids.length === 1 ? 'Delete 1 record?' : `Delete ${pop.ids.length.toLocaleString()} records?`}
          confirmLabel={pop.ids.length === 1 ? 'Delete record' : 'Delete records'}
          danger
          onClose={() => setPop(null)}
          onConfirm={async () => {
            setRange((r) => (r ? single(r.focus) : r));
            if (await deleteRecords(tableId, pop.ids)) setTicked(null);
          }}
        >
          They're removed for everyone. This can't be undone.
        </ConfirmDialog>
      )}
      {pop?.kind === 'rename' && (
        <NamePopover
          anchor={pop.anchor}
          label="Field name"
          initial={pop.field.name}
          submitLabel="Rename"
          onClose={() => setPop(null)}
          onSubmit={async (name) => {
            await api('PATCH', `/fields/${pop.field.id}`, { name } satisfies UpdateFieldRequest);
            await loadTable(tableId);
          }}
        />
      )}
      {pop?.kind === 'edit' && (
        <FieldEditor
          key={pop.field?.id ?? 'new'}
          anchor={pop.anchor}
          field={pop.field}
          tableId={tableId}
          tables={projectTables}
          onConfirm={setPending}
          onClose={() => setPop(null)}
        />
      )}
      <FieldDialogs pending={pending} tableId={tableId} onClose={() => setPending(null)} />
    </>
  );
}

/** A group header's value. Checkboxes say what they are; empty says "Empty".
    The header is one button, so a value is never a link of its own. */
function GroupValue({ field, value, ctx }: { field: Field; value: CellValue; ctx: CellContext }) {
  if (field.type === 'checkbox') return <span>{value ? 'Checked' : 'Unchecked'}</span>;
  if (value === null) return <span className="tb-muted">Empty</span>;
  // Date and time groups are days in the field's zone.
  if (field.type === 'dateTime' && typeof value === 'string') return <span>{formatDate(value)}</span>;
  if (field.type === 'url' || field.type === 'email') return <span className="tb-cell__text">{String(value)}</span>;
  return <CellContent field={field} value={value} ctx={ctx} />;
}

/** "3 values didn't fit Amount", naming every field that had misfits. */
function misfitMessage(misfits: Map<Field, number>): string {
  const n = [...misfits.values()].reduce((a, b) => a + b, 0);
  const names = [...misfits.keys()].map((f) => f.name);
  const where = names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
  return `${n.toLocaleString()} ${n === 1 ? "value didn't" : "values didn't"} fit ${where}`;
}

/** "16 rows", or "6 of 16 rows" once filtered and the table's own count is in. */
function rowCount(shown: number, all: number | string | null | undefined): string {
  const unit = (n: number) => (n === 1 ? 'row' : 'rows');
  if (typeof all !== 'number' || all === shown) return `${shown.toLocaleString()} ${unit(shown)}`;
  return `${shown.toLocaleString()} of ${all.toLocaleString()} ${unit(all)}`;
}

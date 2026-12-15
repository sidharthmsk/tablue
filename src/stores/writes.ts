import type {
  CellValue, CreateRecordsRequest, DeleteRecordsRequest, MoveRecordRequest, RecordInput, RecordsResponse, RecordUpdate,
  TableRecord, UpdateRecordsRequest, Where,
} from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { navigate, withRecord } from '../router.ts';
import { entry, historyFor, same, type Change, type Entry, type Values } from './history.ts';
import { recordCache, type RecordCache, type RecordList, type RecordScope } from './records.ts';
import { loadTable } from './tables.ts';
import { showToast } from './toasts.ts';

/** The server's limit per write request. */
const MAX_WRITE = 1000;
/** The query endpoint's largest page. */
const MAX_QUERY = 500;

/**
 * Which undo entry a write joins. Left out, the write is its own entry;
 * null keeps it out of the history (undo and redo's own writes).
 */
export interface WriteOptions {
  undo?: Entry | null;
  /**
   * A board action hides rows on purpose (ticking done, sorting Triage, bulk
   * moves), so its own hidden-rows toast would be wrong. Edits elsewhere keep it.
   */
  quietHidden?: boolean;
}

/**
 * Edits records. The cache changes at once; if the server refuses, the
 * change goes back and a toast gives the server's message. Then lists whose
 * filter the saved records no longer match drop them. A record that leaves a
 * kanban column is toasted only if the board's filter hides it, and columns
 * of a changed stack field refetch to take it in. Lists sorted by a changed
 * field refetch too. Saved changes go in the undo history. Returns whether
 * every change saved.
 */
export async function updateRecords(tableId: string, updates: RecordUpdate[], opts: WriteOptions = {}): Promise<boolean> {
  const cache = recordCache(tableId);
  const saved: RecordUpdate[] = [];
  const changes: Change[] = [];
  for (let i = 0; i < updates.length; i += MAX_WRITE) {
    const chunk = updates.slice(i, i + MAX_WRITE);
    const before = chunk.map((u) => changeOf(u, cache.get(u.id)?.fields));
    const undos = chunk.map((u) => cache.patch(u.id, u.fields));
    try {
      const res = await api<RecordsResponse>('PATCH', `/tables/${tableId}/records`, { records: chunk } satisfies UpdateRecordsRequest);
      cache.mergeWritten(res.records, res.titles);
      saved.push(...chunk);
      changes.push(...before.filter((c): c is Change => c !== null));
    } catch (e) {
      undos.reverse().forEach((undo) => undo());
      rejected(tableId, e);
    }
  }
  if (changes.length > 0 && opts.undo !== null) historyFor(tableId).add(opts.undo ?? entry('edit'), { kind: 'update', changes });
  if (saved.length === 0) return updates.length === 0;
  const ids = saved.map((u) => u.id);
  const changed = new Set(saved.flatMap((u) => Object.keys(u.fields)));
  const hidden = new Set<string>();
  let searched = false;
  // Cards that left a column, by their board's scope: checked against the whole board next.
  const left = new Map<string, { scope: Scope; ids: Set<string> }>();
  await Promise.all(
    [...cache.lists].map(async (list) => {
      // Cards may have arrived in this column.
      if (list.column && changed.has(list.column.stack)) void list.refresh();
      const held = ids.filter((id) => list.offsetOf(id) !== undefined);
      if (held.length === 0) return;
      for (const id of await hiddenFrom(cache, list.scope, held)) {
        if (!list.remove(id)) continue;
        if (list.column) {
          const scope = { where: list.column.boardWhere, search: list.scope.search };
          const key = JSON.stringify(scope);
          if (!left.has(key)) left.set(key, { scope, ids: new Set() });
          left.get(key)!.ids.add(id);
          continue;
        }
        hidden.add(id);
        if (list.scope.search) searched = true;
      }
      if ((list.scope.sort ?? []).some((s) => changed.has(s.field))) void list.refresh();
    }),
  );
  for (const { scope, ids: moved } of left.values()) {
    for (const id of await hiddenFrom(cache, scope, [...moved])) {
      hidden.add(id);
      if (scope.search) searched = true;
    }
  }
  cache.bumpRevision();
  if (!opts.quietHidden) toastHidden([...hidden], searched);
  return saved.length === updates.length;
}

/** The fields `u` really changes, with their values before; null if none, or if the record isn't loaded to tell. */
function changeOf(u: RecordUpdate, now: Values | undefined): Change | null {
  if (!now) return null;
  const before: Values = {};
  const after: Values = {};
  for (const [f, value] of Object.entries(u.fields)) {
    // A field the list didn't load has an unknown value to go back to.
    if (!(f in now) || same(now[f], value)) continue;
    before[f] = now[f];
    after[f] = value;
  }
  return Object.keys(after).length > 0 ? { id: u.id, before, after } : null;
}

export interface Placement {
  before?: string;
  after?: string;
}

/** Where the view that asked for new records shows them. */
export interface Place {
  list: RecordList;
  /**
   * Where they go in the list, asked once they're written so changes made
   * meanwhile count. Without it, or when it gives undefined, the list refreshes
   * instead (a grouped grid, or a row to insert beside that has gone).
   */
  offset?: () => number | undefined;
}

/**
 * Creates records, at the end or `before`/`after` a record. If `place` is
 * given, a toast names those its list's filter hides, and with an offset the
 * others appear there at once; other lists of the table refresh. Returns the records as stored, or null if the server
 * refused the first chunk. When a later chunk is refused, returns those created
 * so far, so callers can compare its length with `records`.
 */
export async function createRecords(
  tableId: string,
  records: RecordInput[],
  placement: Placement = {},
  place?: Place,
  opts: WriteOptions = {},
): Promise<TableRecord[] | null> {
  const cache = recordCache(tableId);
  const created: TableRecord[] = [];
  let anchor = placement;
  for (let i = 0; i < records.length; i += MAX_WRITE) {
    const body: CreateRecordsRequest = { records: records.slice(i, i + MAX_WRITE), ...anchor };
    try {
      const res = await api<RecordsResponse>('POST', `/tables/${tableId}/records`, body);
      cache.mergeWritten(res.records, res.titles);
      created.push(...res.records);
      // The next chunk goes after this one, keeping the records in order.
      if (anchor.after && res.records.length > 0) anchor = { after: res.records[res.records.length - 1].id };
    } catch (e) {
      rejected(tableId, e);
      break;
    }
  }
  if (created.length === 0) return null;
  const ids = created.map((r) => r.id);
  if (opts.undo !== null) {
    const step = { kind: 'create' as const, records: created.map((r, i) => ({ id: r.id, fields: records[i].fields })) };
    historyFor(tableId).add(opts.undo ?? entry(created.length === 1 ? 'new record' : 'new records'), step);
  }
  for (const list of cache.lists) if (list !== place?.list) void list.refresh();
  if (place) {
    const hidden = new Set(await hiddenFrom(cache, place.list.scope, ids));
    let offset = place.offset?.();
    if (offset === undefined) void place.list.refresh();
    else for (const id of ids) if (!hidden.has(id)) place.list.insert(id, offset++);
    toastHidden([...hidden], !!place.list.scope.search);
  }
  cache.bumpRevision();
  return created;
}

/**
 * Deletes records. Their rows go at once; if the server refuses, the lists
 * refresh. The server's own `delete` event for this tab arrives too, and
 * removing what's already gone changes nothing.
 */
export async function deleteRecords(tableId: string, ids: string[]): Promise<boolean> {
  const cache = recordCache(tableId);
  for (const list of cache.lists) for (const id of ids) list.remove(id);
  for (let i = 0; i < ids.length; i += MAX_WRITE) {
    try {
      await api('DELETE', `/tables/${tableId}/records`, { ids: ids.slice(i, i + MAX_WRITE) } satisfies DeleteRecordsRequest);
    } catch (e) {
      rejected(tableId, e);
      await cache.refreshNow();
      return false;
    }
  }
  cache.forget(ids);
  cache.bumpRevision();
  return true;
}

export interface Move {
  from: RecordList;
  to: RecordList;
  /** Where the record goes in `to`, counted without it. */
  offset: number;
  placement: Placement;
  /** Values to write with the move, such as the card's new column. */
  fields?: Record<string, CellValue>;
}

/**
 * Moves a record between lists, or within one, such as a dragged kanban card.
 * The lists and cache change at once; if the server refuses, they go back and
 * a toast says why. Then the filter check runs on `to`. Moves aren't in the undo history.
 */
export async function moveRecord(tableId: string, id: string, { from, to, offset, placement, fields }: Move): Promise<boolean> {
  const cache = recordCache(tableId);
  const undo = fields ? cache.patch(id, fields) : () => {};
  from.remove(id);
  to.insert(id, offset);
  try {
    const res = await api<RecordsResponse>('POST', `/tables/${tableId}/records/${id}/move`, { ...placement, fields } satisfies MoveRecordRequest);
    cache.mergeWritten(res.records, res.titles);
  } catch (e) {
    undo();
    rejected(tableId, e);
    void from.refresh();
    if (to !== from) void to.refresh();
    return false;
  }
  if ((await hiddenFrom(cache, to.scope, [id])).length > 0 && to.remove(id)) toastHidden([id], !!to.scope.search);
  for (const list of cache.lists) if (list !== from && list !== to) void list.refresh();
  cache.bumpRevision();
  return true;
}

type Scope = Pick<RecordScope, 'where' | 'search'>;

/**
 * The IDs among `ids` that `scope`'s filter or search no longer shows, asked
 * of the server so the answer always agrees with the query compiler.
 * Nothing is hidden when the check itself fails.
 */
async function hiddenFrom(cache: RecordCache, { where, search }: Scope, ids: string[]): Promise<string[]> {
  if (!where && !search) return [];
  const hidden: string[] = [];
  for (let i = 0; i < ids.length; i += MAX_QUERY) {
    const chunk = ids.slice(i, i + MAX_QUERY);
    const byId: Where = { id: { in: chunk } };
    try {
      const res = await cache.query({ where: where ? { and: [where, byId] } : byId, search, fields: [], limit: MAX_QUERY });
      const shown = new Set(res.records.map((r) => r.id));
      hidden.push(...chunk.filter((id) => !shown.has(id)));
    } catch {
      // Can't tell; leave the list as it is.
    }
  }
  return hidden;
}

/** `searched`: a search, not only the filter, may be what hides them. */
function toastHidden(ids: string[], searched: boolean) {
  const by = searched ? "this view's filter or search" : "this view's filter";
  if (ids.length === 1) {
    showToast(`The record you edited is hidden by ${by}`, {
      label: 'Open record',
      onSelect: () => navigate(withRecord(ids[0])),
    });
  } else if (ids.length > 1) {
    showToast(`${ids.length.toLocaleString()} records you edited are hidden by ${by}`);
  }
}

function rejected(tableId: string, e: unknown) {
  const error = asApiError(e);
  showToast(error.message);
  // Someone deleted a field this tab still shows.
  if (error.code === 'field_not_found') void loadTable(tableId).catch(() => {});
}

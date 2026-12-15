import { useEffect, useMemo, useSyncExternalStore } from 'react';
import type { CellValue, QueryRequest, QueryResponse, RecordOp, TableRecord, Where } from '../../shared/types.ts';
import { api, asApiError, type ApiError } from '../api.ts';
import { createStore, type Store } from './store.ts';

export const PAGE_SIZE = 100;
/** Live events wait this long, so a burst of them becomes one refetch. */
export const REFRESH_DELAY = 150;
/** Pages kept per list; the farthest from the newest go first, but never ones the view shows. */
const MAX_PAGES = 40;
/** Records a cache keeps before it drops those that no list shows and no sheet holds. */
const MAX_CACHED = 5000;
/** The query endpoint's largest page. */
const MAX_LIMIT = 500;

/** What a view asks for. Offsets and limits are the list's business. */
export type RecordScope = Omit<QueryRequest, 'limit' | 'offset' | 'cursor'>;
export type QueryFn = (req: QueryRequest) => Promise<QueryResponse>;
export type { RecordOp };

/**
 * One table's records by ID, shared by every view of the table, so an edit or
 * a live event shows everywhere at once.
 */
export class RecordCache {
  readonly tableId: string;
  readonly query: QueryFn;
  /** Bumped on every change to a record or title. */
  readonly version: Store<number> = createStore(0);
  /** Bumped when counts or totals may have changed, so views refetch them. */
  readonly revision: Store<number> = createStore(0);
  readonly lists = new Set<RecordList>();
  private readonly records = new Map<string, TableRecord>();
  private titleMap: Record<string, string | null> = {};
  private readonly held = new Map<string, number>();
  /** Ticks on every local write; `writtenAt` holds each record's last tick. */
  private clock = 0;
  private readonly writtenAt = new Map<string, number>();
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(tableId: string, query?: QueryFn) {
    this.tableId = tableId;
    this.query = query ?? ((req) => api<QueryResponse>('POST', `/tables/${tableId}/records/query`, req));
  }

  get(id: string): TableRecord | undefined {
    return this.records.get(id);
  }

  /** Primary values of linked records, by record ID. */
  get titles(): Readonly<Record<string, string | null>> {
    return this.titleMap;
  }

  get size(): number {
    return this.records.size;
  }

  /** The write clock. A fetch reads it as it starts and passes it to `merge`. */
  get writeClock(): number {
    return this.clock;
  }

  /**
   * Adds or updates records. Fields missing from `records` keep their cached
   * values. With `fetchedAt` (the write clock when the fetch started), records
   * written locally since then are skipped, so a stale response can't revert them.
   */
  merge(records: TableRecord[], titles: Record<string, string | null> = {}, fetchedAt?: number) {
    for (const r of records) {
      if (fetchedAt !== undefined && (this.writtenAt.get(r.id) ?? 0) > fetchedAt) continue;
      const old = this.records.get(r.id);
      this.records.set(r.id, old ? { id: r.id, fields: { ...old.fields, ...r.fields } } : r);
    }
    if (Object.keys(titles).length > 0) this.titleMap = { ...this.titleMap, ...titles };
    this.changed();
  }

  /** Merges records a write returned, as confirmed values that fetches started earlier won't overwrite. */
  mergeWritten(records: TableRecord[], titles: Record<string, string | null> = {}) {
    this.merge(records, titles);
    for (const r of records) this.stamp(r.id);
  }

  /**
   * Changes a record's fields at once. The returned function puts back each
   * field that still holds the value this patch set.
   */
  patch(id: string, fields: Record<string, CellValue>): () => void {
    const old = this.records.get(id);
    if (!old) return () => {};
    const before: Record<string, CellValue> = {};
    for (const key of Object.keys(fields)) before[key] = old.fields[key] ?? null;
    this.records.set(id, { id, fields: { ...old.fields, ...fields } });
    this.stamp(id);
    this.changed();
    return () => {
      const now = this.records.get(id);
      if (!now) return;
      const restore: Record<string, CellValue> = {};
      for (const key of Object.keys(fields)) if (now.fields[key] === fields[key]) restore[key] = before[key];
      if (Object.keys(restore).length === 0) return;
      this.records.set(id, { id, fields: { ...now.fields, ...restore } });
      this.stamp(id);
      this.changed();
    };
  }

  forget(ids: Iterable<string>) {
    let any = false;
    for (const id of ids) {
      this.writtenAt.delete(id);
      any = this.records.delete(id) || any;
    }
    if (any) this.changed();
  }

  /** Keeps a record through pruning, for the record sheet. Returns the release. */
  hold(id: string): () => void {
    this.held.set(id, (this.held.get(id) ?? 0) + 1);
    return () => {
      const n = (this.held.get(id) ?? 1) - 1;
      if (n <= 0) this.held.delete(id);
      else this.held.set(id, n);
    };
  }

  /** Drops records that no list shows and nothing holds, once the cache is large. */
  prune() {
    if (this.records.size <= MAX_CACHED) return;
    const keep = new Set(this.held.keys());
    for (const list of this.lists) for (const id of list.loadedIds()) keep.add(id);
    for (const id of [...this.records.keys()]) {
      if (keep.has(id)) continue;
      this.records.delete(id);
      this.writtenAt.delete(id);
    }
  }

  /** Fetches these records again with every field. Ones the server no longer has are treated as deleted. */
  async refetch(ids: string[]) {
    for (let i = 0; i < ids.length; i += MAX_LIMIT) {
      const chunk = ids.slice(i, i + MAX_LIMIT);
      const where: Where = { id: { in: chunk } };
      try {
        const fetchedAt = this.clock;
        const res = await this.query({ where, limit: MAX_LIMIT });
        this.merge(res.records, res.titles, fetchedAt);
        const found = new Set(res.records.map((r) => r.id));
        // Deleted since the event (a delete's cascaded update can arrive after the delete): treat as deleted.
        this.gone(chunk.filter((id) => !found.has(id)));
      } catch {
        // The list refresh that follows every event tries again.
      }
    }
  }

  /** A live change to this table from another tab or from psql. */
  onRecordEvent(op: RecordOp, ids: string[]) {
    if (op === 'update') {
      void this.refetch(ids.filter((id) => this.records.has(id)));
    } else if (op === 'delete') {
      this.gone(ids);
    } else if (op === 'bulk') {
      void this.refetch([...this.held.keys()]);
    }
    this.scheduleRefresh();
  }

  /** Refreshes every list after REFRESH_DELAY; calls in between wait for the last. */
  scheduleRefresh() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.refreshNow(), REFRESH_DELAY);
  }

  async refreshNow() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.bumpRevision();
    await Promise.all([...this.lists].map((list) => list.refresh()));
  }

  bumpRevision() {
    this.revision.set(this.revision.get() + 1);
  }

  /** Records that no longer exist: out of every list and the cache. Repeating it changes nothing. */
  private gone(ids: string[]) {
    if (ids.length === 0) return;
    for (const list of this.lists) for (const id of ids) list.remove(id);
    this.forget(ids);
  }

  private stamp(id: string) {
    this.writtenAt.set(id, ++this.clock);
  }

  private changed() {
    this.version.set(this.version.get() + 1);
  }
}

export interface ListState {
  /** Records matching the scope, or null before the first page arrives. */
  total: number | null;
  /** Record IDs per page number. */
  pages: ReadonlyMap<number, readonly string[]>;
  error: ApiError | null;
  /** A non-blocking search warning from the server. */
  warning: string | null;
  /** File-text excerpts for search hits, by record ID. */
  snippets: Readonly<Record<string, string>>;
}

/** What makes a list one column of a kanban board. */
export interface Column {
  /** The field the board stacks by. */
  stack: string;
  /** The board's own filter: a card that leaves its column is checked against this and the list's search. */
  boardWhere: Where | undefined;
}

/** One scope's record IDs in order, fetched a page at a time. The records live in the cache. */
export class RecordList {
  readonly store: Store<ListState> = createStore<ListState>({ total: null, pages: new Map(), error: null, warning: null, snippets: {} });
  readonly cache: RecordCache;
  readonly scope: RecordScope;
  readonly pageSize: number;
  readonly column: Column | null;
  private readonly loading = new Map<number, Promise<void>>();
  /** The pages the view last asked for; a refresh refetches these. */
  private visible: number[] = [];
  /** Bumped by refresh, retry and local changes, so pages fetched before them are dropped. */
  private generation = 0;
  /** A refresh is in flight; a local change makes it run again. */
  private refreshing = false;
  private rerun = false;

  constructor(cache: RecordCache, scope: RecordScope, pageSize = PAGE_SIZE, column: Column | null = null) {
    this.cache = cache;
    this.scope = scope;
    this.pageSize = pageSize;
    this.column = column;
  }

  /** Starts receiving live refreshes. */
  attach() {
    this.cache.lists.add(this);
  }

  detach() {
    this.cache.lists.delete(this);
  }

  idAt(offset: number): string | undefined {
    return this.store.get().pages.get(Math.floor(offset / this.pageSize))?.[offset % this.pageSize];
  }

  recordAt(offset: number): TableRecord | undefined {
    const id = this.idAt(offset);
    return id === undefined ? undefined : this.cache.get(id);
  }

  offsetOf(id: string): number | undefined {
    for (const [page, ids] of this.store.get().pages) {
      const i = ids.indexOf(id);
      if (i >= 0) return page * this.pageSize + i;
    }
    return undefined;
  }

  loadedIds(): string[] {
    return [...this.store.get().pages.values()].flat();
  }

  /** The pages a view shows: loads any that are missing or short, and remembers them for refreshes. */
  ensure(pages: Iterable<number>): Promise<void> {
    this.visible = [...pages];
    return this.fetchPages(this.visible);
  }

  /** Loads pages for a one-off read, such as copying a range. Resolves when they're all loaded. */
  fetchPages(pages: Iterable<number>): Promise<void> {
    const waits: Promise<void>[] = [];
    for (const page of pages) {
      const pending = this.loading.get(page);
      if (pending) waits.push(pending);
      else if (this.needs(page)) waits.push(this.load(page));
    }
    return Promise.all(waits).then(() => {});
  }

  /** Forgets the error and every page, and loads the first page again. */
  retry() {
    this.generation++;
    this.loading.clear();
    this.store.set({ ...this.store.get(), pages: new Map(), error: null, warning: null, snippets: {} });
    void this.fetchPages([0]);
  }

  /** Fetches the total and the view's pages again, and drops every other page. */
  async refresh(): Promise<void> {
    const generation = ++this.generation;
    this.loading.clear();
    this.refreshing = true;
    const wanted = [...new Set(this.visible)];
    if (wanted.length === 0) wanted.push(0);
    const fetchedAt = this.cache.writeClock;
    try {
      const results = await Promise.all(wanted.map((page) => this.cache.query(this.request(page))));
      if (generation !== this.generation) return;
      const pages = new Map<number, string[]>();
      let total = results[0].total;
      let warning: string | null = null;
      let snippets: Record<string, string> = {};
      results.forEach((res, i) => {
        this.cache.merge(res.records, res.titles, fetchedAt);
        pages.set(wanted[i], res.records.map((r) => r.id));
        warning ??= res.warning ?? null;
        Object.assign(snippets, res.searchSnippets ?? {});
        if (res.records.length < this.pageSize) total = Math.min(total, wanted[i] * this.pageSize + res.records.length);
      });
      for (const page of [...pages.keys()]) if (page > 0 && page * this.pageSize >= total) pages.delete(page);
      this.store.set({ total, pages, error: null, warning, snippets });
    } catch (e) {
      if (generation === this.generation) this.store.set({ ...this.store.get(), error: asApiError(e) });
    } finally {
      if (generation === this.generation) this.refreshing = false;
    }
  }

  /**
   * A local insert or removal outdates pages fetched before it: drop them, and
   * run an interrupted refresh again (once, after the current batch of changes).
   */
  private outdate() {
    this.generation++;
    this.loading.clear();
    if (!this.refreshing || this.rerun) return;
    this.rerun = true;
    queueMicrotask(() => {
      this.rerun = false;
      void this.refresh();
    });
  }

  /**
   * Takes `id` out, as when an edit hides it. Following loaded pages shift up;
   * pages after a gap are dropped, except ones the view shows (the edited row's
   * may be one), which lose their first ID to the page before and load again.
   * Returns whether the list held it.
   */
  remove(id: string): boolean {
    const offset = this.offsetOf(id);
    if (offset === undefined) return false;
    const s = this.store.get();
    const pages = copyPages(s.pages);
    let q = Math.floor(offset / this.pageSize);
    pages.get(q)!.splice(offset % this.pageSize, 1);
    for (; pages.has(q + 1); q++) {
      const first = pages.get(q + 1)!.shift();
      if (first === undefined) break;
      pages.get(q)!.push(first);
    }
    if (q > 0 && pages.get(q)?.length === 0) pages.delete(q);
    for (const [page, ids] of [...pages]) {
      if (page <= q) continue;
      if (this.visible.includes(page) && ids.length > 1) ids.shift();
      else pages.delete(page);
    }
    this.store.set({ ...s, total: s.total === null ? null : s.total - 1, pages });
    this.outdate();
    return true;
  }

  /**
   * Puts `id` at `offset`, as when a record is created there. Following loaded
   * pages shift down; pages after a gap are dropped.
   */
  insert(id: string, offset: number) {
    if (this.offsetOf(id) !== undefined) return;
    const s = this.store.get();
    const pages = copyPages(s.pages);
    let q = Math.floor(offset / this.pageSize);
    // Right after a full loaded page, as when adding to a list whose total is a multiple of the page size.
    if (q > 0 && offset % this.pageSize === 0 && !pages.has(q) && pages.get(q - 1)?.length === this.pageSize) pages.set(q, []);
    const page = pages.get(q);
    if (page) {
      page.splice(Math.min(offset % this.pageSize, page.length), 0, id);
      while (pages.get(q)!.length > this.pageSize) {
        const over = pages.get(q)!.pop()!;
        if (!pages.has(q + 1)) break;
        pages.get(q + 1)!.unshift(over);
        q++;
      }
    }
    for (const p of [...pages.keys()]) if (p > q) pages.delete(p);
    this.store.set({ ...s, total: (s.total ?? 0) + 1, pages });
    this.outdate();
  }

  private request(page: number): QueryRequest {
    return { ...this.scope, offset: page * this.pageSize, limit: this.pageSize };
  }

  /** Missing, or shorter than the total says it should be. */
  private needs(page: number): boolean {
    const { pages, total } = this.store.get();
    const ids = pages.get(page);
    if (!ids) return true;
    if (total === null) return false;
    return ids.length < Math.min(this.pageSize, total - page * this.pageSize);
  }

  private load(page: number): Promise<void> {
    const generation = this.generation;
    const fetchedAt = this.cache.writeClock;
    const offset = page * this.pageSize;
    const done: Promise<void> = this.cache
      .query(this.request(page))
      .then(
        (res) => {
          if (generation !== this.generation) return;
          this.cache.merge(res.records, res.titles, fetchedAt);
          const s = this.store.get();
          const pages = new Map(s.pages);
          pages.set(page, res.records.map((r) => r.id));
          evict(pages, page, this.visible);
          // A short page means nothing follows it, whatever the count said.
          const total = res.records.length < this.pageSize ? offset + res.records.length : res.total;
          this.store.set({ total, pages, error: null, warning: res.warning ?? null, snippets: { ...s.snippets, ...(res.searchSnippets ?? {}) } });
          this.cache.prune();
        },
        (e) => {
          if (generation === this.generation) this.store.set({ ...this.store.get(), error: asApiError(e) });
        },
      )
      .finally(() => {
        if (this.loading.get(page) === done) this.loading.delete(page);
      });
    this.loading.set(page, done);
    return done;
  }
}

function copyPages(pages: ReadonlyMap<number, readonly string[]>): Map<number, string[]> {
  return new Map([...pages].map(([page, ids]) => [page, [...ids]]));
}

/** Drops the pages farthest from `near` past MAX_PAGES, keeping `near` and every page in `keep`. */
function evict(pages: Map<number, readonly string[]>, near: number, keep: readonly number[]) {
  while (pages.size > MAX_PAGES) {
    let far = near;
    for (const p of pages.keys()) if (!keep.includes(p) && Math.abs(p - near) > Math.abs(far - near)) far = p;
    if (far === near) return;
    pages.delete(far);
  }
}

const caches = new Map<string, RecordCache>();

/** The table's cache, made on first use. */
export function recordCache(tableId: string): RecordCache {
  let cache = caches.get(tableId);
  if (!cache) {
    cache = new RecordCache(tableId);
    caches.set(tableId, cache);
  }
  return cache;
}

export function existingCache(tableId: string): RecordCache | undefined {
  return caches.get(tableId);
}

export function allCaches(): RecordCache[] {
  return [...caches.values()];
}

/** The list the current view shows, for the record sheet's previous and next. */
export const currentList = createStore<RecordList | null>(null);

/** A list for `scope`, replaced whenever the scope changes. Re-renders on list and cache changes. */
export function useRecordList(tableId: string, scope: RecordScope, pageSize = PAGE_SIZE) {
  const key = JSON.stringify(scope);
  const list = useMemo(() => new RecordList(recordCache(tableId), scope, pageSize), [tableId, key, pageSize]);
  useEffect(() => {
    list.attach();
    void list.ensure([0]);
    return () => list.detach();
  }, [list]);
  const state = useSyncExternalStore(list.store.subscribe, list.store.get);
  useSyncExternalStore(list.cache.version.subscribe, list.cache.version.get);
  return { list, cache: list.cache, state };
}

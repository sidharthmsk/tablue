import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { QueryRequest, TableRecord, Where } from '../../shared/types.ts';
import { RecordCache, RecordList, type QueryFn } from './records.ts';

/** An in-memory table answering the query endpoint, recording every request. */
function fakeServer(count: number) {
  const server = {
    rows: Array.from({ length: count }, (_, i): TableRecord => ({ id: `rec_${i}`, fields: { fld_name: `Row ${i}` } })),
    calls: [] as QueryRequest[],
    query: (async (req) => {
      server.calls.push(req);
      const where = req.where as { id?: { in: string[] } } | undefined;
      const matching = where?.id ? server.rows.filter((r) => where.id!.in.includes(r.id)) : server.rows;
      const offset = req.offset ?? 0;
      const limit = req.limit ?? 100;
      return { records: matching.slice(offset, offset + limit), total: matching.length, titles: {}, cursor: null };
    }) as QueryFn,
  };
  return server;
}

/** Lets every pending promise settle: waits for a macrotask the fake timers don't touch. */
const flush = () =>
  new Promise<void>((resolve) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      resolve();
    };
    port2.postMessage(null);
  });

const ids = (list: RecordList, page: number) => list.store.get().pages.get(page);

describe('RecordCache', () => {
  const record = (id: string, fields: TableRecord['fields']): TableRecord => ({ id, fields });

  it('merges records field by field', () => {
    const cache = new RecordCache('tbl_1', fakeServer(0).query);
    cache.merge([record('rec_a', { fld_name: 'A', fld_amt: 1 })], { rec_x: 'X' });
    cache.merge([record('rec_a', { fld_amt: 2 })]);
    expect(cache.get('rec_a')?.fields).toEqual({ fld_name: 'A', fld_amt: 2 });
    expect(cache.titles).toEqual({ rec_x: 'X' });
  });

  it('patches and undoes', () => {
    const cache = new RecordCache('tbl_1', fakeServer(0).query);
    cache.merge([record('rec_a', { fld_name: 'A', fld_amt: 1 })]);
    const v = cache.version.get();
    const undo = cache.patch('rec_a', { fld_amt: 5 });
    expect(cache.get('rec_a')?.fields).toEqual({ fld_name: 'A', fld_amt: 5 });
    expect(cache.version.get()).toBeGreaterThan(v);
    undo();
    expect(cache.get('rec_a')?.fields).toEqual({ fld_name: 'A', fld_amt: 1 });
  });

  it('undoes only fields nothing newer has changed', () => {
    const cache = new RecordCache('tbl_1', fakeServer(0).query);
    cache.merge([record('rec_a', { fld_name: 'A', fld_amt: 1 })]);
    const undoFirst = cache.patch('rec_a', { fld_name: 'B', fld_amt: 2 });
    cache.patch('rec_a', { fld_amt: 3 });
    undoFirst();
    expect(cache.get('rec_a')?.fields).toEqual({ fld_name: 'A', fld_amt: 3 });
  });

  it('treats a missing field as null when undoing', () => {
    const cache = new RecordCache('tbl_1', fakeServer(0).query);
    cache.merge([record('rec_a', {})]);
    cache.patch('rec_a', { fld_amt: 2 })();
    expect(cache.get('rec_a')?.fields).toEqual({ fld_amt: null });
  });

  it('ignores patches and undos for records it does not have', () => {
    const cache = new RecordCache('tbl_1', fakeServer(0).query);
    cache.merge([record('rec_a', { fld_amt: 1 })]);
    const undo = cache.patch('rec_a', { fld_amt: 2 });
    cache.forget(['rec_a']);
    undo();
    expect(cache.get('rec_a')).toBeUndefined();
    cache.patch('rec_b', { fld_amt: 2 })();
    expect(cache.get('rec_b')).toBeUndefined();
  });

  it('treats refetched records the server no longer has as deleted', async () => {
    const server = fakeServer(3);
    const cache = new RecordCache('tbl_1', server.query);
    const list = new RecordList(cache, {}, 10);
    list.attach();
    await list.ensure([0]);
    server.calls.length = 0;
    server.rows = server.rows.filter((r) => r.id !== 'rec_1');
    server.rows[0] = record('rec_0', { fld_name: 'Changed' });
    await cache.refetch(['rec_0', 'rec_1']);
    expect(server.calls[0].where).toEqual({ id: { in: ['rec_0', 'rec_1'] } });
    expect(cache.get('rec_0')?.fields.fld_name).toBe('Changed');
    expect(cache.get('rec_1')).toBeUndefined();
    // No hole in the list, and a later refetch doesn't bring it back.
    expect(list.store.get().total).toBe(2);
    expect(list.idAt(1)).toBe('rec_2');
    await cache.refetch(['rec_1']);
    expect(cache.get('rec_1')).toBeUndefined();
  });

  it('prunes records nothing shows once it is large', async () => {
    const server = fakeServer(6000);
    const cache = new RecordCache('tbl_1', server.query);
    cache.merge(server.rows);
    const release = cache.hold('rec_5999');
    const list = new RecordList(cache, {}, 10);
    list.attach();
    await list.ensure([0]); // loading a page prunes
    cache.prune();
    expect(cache.size).toBe(11);
    expect(cache.get('rec_5999')).toBeDefined();
    release();
  });
});

describe('RecordList paging', () => {
  it('loads pages into the cache and finds records by offset', async () => {
    const server = fakeServer(25);
    const cache = new RecordCache('tbl_1', server.query);
    const list = new RecordList(cache, { sort: [] }, 10);
    await list.ensure([0, 2]);
    expect(server.calls.map((c) => [c.offset, c.limit])).toEqual([[0, 10], [20, 10]]);
    expect(list.store.get().total).toBe(25);
    expect(list.idAt(21)).toBe('rec_21');
    expect(list.recordAt(3)?.fields.fld_name).toBe('Row 3');
    expect(list.offsetOf('rec_22')).toBe(22);
    expect(list.idAt(15)).toBeUndefined();
  });

  it('shares a page that is already loading', async () => {
    const server = fakeServer(25);
    const list = new RecordList(new RecordCache('tbl_1', server.query), {}, 10);
    await Promise.all([list.ensure([0]), list.ensure([0])]);
    await list.ensure([0]);
    expect(server.calls).toHaveLength(1);
  });

  it('takes the total from a short page', async () => {
    const server = fakeServer(5);
    const query: QueryFn = async (req) => ({ ...(await server.query(req)), total: 99 });
    const list = new RecordList(new RecordCache('tbl_1', query), {}, 10);
    await list.ensure([0]);
    expect(list.store.get().total).toBe(5);
  });

  it('evicts far pages but never the ones the view shows', async () => {
    const server = fakeServer(1000);
    const list = new RecordList(new RecordCache('tbl_1', server.query), {}, 10);
    await list.ensure([0]);
    await list.fetchPages(Array.from({ length: 60 }, (_, i) => i + 1));
    expect(list.store.get().pages.size).toBe(40);
    expect(list.idAt(0)).toBe('rec_0');
  });

  it('keeps the error and clears it on retry', async () => {
    let fail = true;
    const server = fakeServer(5);
    const query: QueryFn = async (req) => {
      if (fail) throw new Error('down');
      return server.query(req);
    };
    const list = new RecordList(new RecordCache('tbl_1', query), {}, 10);
    await list.ensure([0]);
    expect(list.store.get().error).not.toBeNull();
    fail = false;
    list.retry();
    await flush();
    expect(list.store.get().error).toBeNull();
    expect(list.idAt(0)).toBe('rec_0');
  });
});

describe('RecordList local changes', () => {
  async function loaded(count: number, pages: number[]) {
    const server = fakeServer(count);
    const list = new RecordList(new RecordCache('tbl_1', server.query), {}, 10);
    await list.ensure(pages);
    return { server, list };
  }

  it('removes an ID and shifts the following loaded pages up', async () => {
    const { list } = await loaded(30, [0, 1, 2]);
    expect(list.remove('rec_5')).toBe(true);
    expect(list.store.get().total).toBe(29);
    expect(ids(list, 0)).toEqual(['rec_0', 'rec_1', 'rec_2', 'rec_3', 'rec_4', 'rec_6', 'rec_7', 'rec_8', 'rec_9', 'rec_10']);
    expect(ids(list, 1)?.[0]).toBe('rec_11');
    expect(ids(list, 2)).toHaveLength(9);
    expect(list.remove('rec_5')).toBe(false);
  });

  it('drops pages after a gap when removing', async () => {
    const { list } = await loaded(40, [0, 2, 3]);
    await list.ensure([0]);
    list.remove('rec_1');
    expect([...list.store.get().pages.keys()]).toEqual([0]);
  });

  it('keeps a shown page after a gap when removing, shifted up and short', async () => {
    const { server, list } = await loaded(50, [0, 3]);
    list.remove('rec_1');
    expect(ids(list, 3)?.[0]).toBe('rec_31');
    expect(list.offsetOf('rec_35')).toBe(34);
    server.rows = server.rows.filter((r) => r.id !== 'rec_1');
    await list.ensure([0, 3]);
    expect(ids(list, 3)).toEqual(server.rows.slice(30, 40).map((r) => r.id));
  });

  it('refetches a page left short by a removal', async () => {
    const { server, list } = await loaded(30, [0]);
    list.remove('rec_0');
    server.rows = server.rows.slice(1);
    const before = server.calls.length;
    await list.ensure([0]);
    expect(server.calls.length).toBe(before + 1);
    expect(ids(list, 0)).toHaveLength(10);
  });

  it('inserts an ID and pushes the overflow into the next loaded page', async () => {
    const { list } = await loaded(20, [0, 1]);
    list.insert('rec_new', 3);
    expect(list.store.get().total).toBe(21);
    expect(ids(list, 0)?.slice(2, 5)).toEqual(['rec_2', 'rec_new', 'rec_3']);
    expect(ids(list, 1)?.[0]).toBe('rec_9');
    // Page 1 gained rec_9 and pushed rec_19 out, since page 2 isn't loaded.
    expect(ids(list, 1)).toHaveLength(10);
  });

  it('inserts at the end of a short last page', async () => {
    const { list } = await loaded(5, [0]);
    list.insert('rec_new', 5);
    expect(ids(list, 0)).toEqual(['rec_0', 'rec_1', 'rec_2', 'rec_3', 'rec_4', 'rec_new']);
    expect(list.store.get().total).toBe(6);
  });

  it('starts the next page when inserting after a full last page', async () => {
    const { list } = await loaded(20, [0, 1]);
    list.insert('rec_new', 20);
    list.insert('rec_new2', 21);
    expect(ids(list, 2)).toEqual(['rec_new', 'rec_new2']);
    expect(list.offsetOf('rec_new2')).toBe(21);
    expect(list.store.get().total).toBe(22);
  });

  it('drops pages after the insert when its page is not loaded', async () => {
    const { list } = await loaded(40, [0, 3]);
    list.insert('rec_new', 15);
    expect([...list.store.get().pages.keys()]).toEqual([0]);
    expect(list.store.get().total).toBe(41);
  });
});

describe('RecordList refresh', () => {
  it('refetches the pages last asked for and drops the rest', async () => {
    const server = fakeServer(50);
    const list = new RecordList(new RecordCache('tbl_1', server.query), {}, 10);
    await list.ensure([0, 1]);
    await list.ensure([3]);
    server.rows = server.rows.slice(0, 35);
    server.calls.length = 0;
    await list.refresh();
    expect(server.calls.map((c) => c.offset)).toEqual([30]);
    expect([...list.store.get().pages.keys()]).toEqual([3]);
    expect(list.store.get().total).toBe(35);
  });

  it('ignores a page that arrives after a refresh began', async () => {
    const server = fakeServer(30);
    let release: () => void = () => {};
    let hold = false;
    const query: QueryFn = async (req) => {
      const res = await server.query(req);
      if (hold) await new Promise<void>((r) => (release = r));
      return res;
    };
    const list = new RecordList(new RecordCache('tbl_1', query), {}, 10);
    await list.ensure([0]);
    hold = true;
    const stale = list.fetchPages([1]);
    await flush();
    hold = false;
    server.rows[10] = { id: 'rec_fresh', fields: {} };
    await list.refresh();
    release();
    await stale;
    expect(list.store.get().pages.has(1)).toBe(false);
  });
});

describe('RecordCache live events', () => {
  beforeEach(() => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] }));
  afterEach(() => vi.useRealTimers());

  async function attached(count: number) {
    const server = fakeServer(count);
    const cache = new RecordCache('tbl_1', server.query);
    const list = new RecordList(cache, {}, 10);
    list.attach();
    await list.ensure([0]);
    server.calls.length = 0;
    return { server, cache, list };
  }

  it('refetches updated records it holds, then refreshes lists once', async () => {
    const { server, cache } = await attached(20);
    const revision = cache.revision.get();
    cache.onRecordEvent('update', ['rec_2', 'rec_15']);
    cache.onRecordEvent('update', ['rec_3']);
    await flush();
    expect(server.calls.map((c) => c.where)).toEqual([{ id: { in: ['rec_2'] } }, { id: { in: ['rec_3'] } }] satisfies Where[]);
    vi.advanceTimersByTime(149);
    expect(server.calls).toHaveLength(2);
    vi.advanceTimersByTime(1);
    await flush();
    expect(server.calls.map((c) => c.offset)).toEqual([undefined, undefined, 0]);
    expect(cache.revision.get()).toBe(revision + 1);
  });

  it('removes deleted records from lists and the cache at once, and only once', async () => {
    const { cache, list } = await attached(20);
    cache.onRecordEvent('delete', ['rec_1', 'rec_99']);
    cache.onRecordEvent('delete', ['rec_1']);
    expect(list.offsetOf('rec_1')).toBeUndefined();
    expect(list.store.get().total).toBe(19);
    expect(cache.get('rec_1')).toBeUndefined();
  });

  it('does not refetch an update for a record already deleted', async () => {
    const { server, cache } = await attached(20);
    cache.onRecordEvent('delete', ['rec_3']);
    cache.onRecordEvent('update', ['rec_3']);
    await flush();
    expect(server.calls.some((c) => JSON.stringify(c.where ?? null).includes('rec_3'))).toBe(false);
    expect(cache.get('rec_3')).toBeUndefined();
  });

  it('only refreshes on insert and bulk', async () => {
    const { server, cache } = await attached(20);
    cache.onRecordEvent('insert', ['rec_20']);
    cache.onRecordEvent('bulk', []);
    await flush();
    expect(server.calls).toHaveLength(0);
    vi.advanceTimersByTime(150);
    await flush();
    expect(server.calls).toHaveLength(1);
  });

  it('refetches held records on bulk', async () => {
    const { server, cache } = await attached(20);
    cache.hold('rec_4');
    cache.onRecordEvent('bulk', []);
    await flush();
    expect(server.calls[0]?.where).toEqual({ id: { in: ['rec_4'] } });
  });

  it('stops refreshing a detached list', async () => {
    const { server, cache, list } = await attached(20);
    list.detach();
    cache.onRecordEvent('insert', []);
    vi.advanceTimersByTime(150);
    await flush();
    expect(server.calls).toHaveLength(0);
  });
});

describe('RecordCache write clock', () => {
  /** A server whose responses can be held after they're computed, as when a write commits while they're in flight. */
  function gated(count: number) {
    const server = fakeServer(count);
    let gate: Promise<void> | null = null;
    let open = () => {};
    const query: QueryFn = async (req) => {
      const res = await server.query(req);
      if (gate) await gate;
      return res;
    };
    return {
      server,
      cache: new RecordCache('tbl_1', query),
      hold: () => (gate = new Promise<void>((r) => (open = r))),
      release: () => {
        gate = null;
        open();
      },
    };
  }

  it('keeps a patch over a page load that started before it', async () => {
    const { cache, hold, release } = gated(5);
    const list = new RecordList(cache, {}, 10);
    hold();
    const stale = list.ensure([0]);
    await flush();
    cache.merge([{ id: 'rec_1', fields: { fld_name: 'Row 1' } }]);
    cache.patch('rec_1', { fld_name: 'Mine' });
    release();
    await stale;
    expect(cache.get('rec_1')?.fields.fld_name).toBe('Mine');
    expect(list.recordAt(2)?.fields.fld_name).toBe('Row 2');
    expect(list.idAt(1)).toBe('rec_1');
  });

  it('keeps a confirmed write over a refresh and a refetch that started before it', async () => {
    const { cache, hold, release } = gated(5);
    const list = new RecordList(cache, {}, 10);
    await list.ensure([0]);
    hold();
    const refresh = list.refresh();
    const refetch = cache.refetch(['rec_1']);
    await flush();
    cache.mergeWritten([{ id: 'rec_1', fields: { fld_name: 'Saved' } }]);
    release();
    await Promise.all([refresh, refetch]);
    expect(cache.get('rec_1')?.fields.fld_name).toBe('Saved');
  });

  it('merges a fetch that started after the write', async () => {
    const { server, cache } = gated(5);
    const list = new RecordList(cache, {}, 10);
    await list.ensure([0]);
    cache.patch('rec_1', { fld_name: 'Mine' });
    server.rows[1] = { id: 'rec_1', fields: { fld_name: 'Server' } };
    await cache.refetch(['rec_1']);
    expect(cache.get('rec_1')?.fields.fld_name).toBe('Server');
    cache.mergeWritten([{ id: 'rec_1', fields: { fld_name: 'Saved' } }]);
    server.rows[1] = { id: 'rec_1', fields: { fld_name: 'Later' } };
    await list.refresh();
    expect(cache.get('rec_1')?.fields.fld_name).toBe('Later');
  });

  it('drops a page load that started before a local insert', async () => {
    const { cache, hold, release } = gated(30);
    const list = new RecordList(cache, {}, 10);
    await list.ensure([0]);
    hold();
    const stale = list.fetchPages([1]);
    await flush();
    list.insert('rec_new', 5);
    release();
    await stale;
    expect(list.store.get().pages.has(1)).toBe(false);
    expect(list.offsetOf('rec_new')).toBe(5);
  });

  it('runs a refresh again after a local insert lands mid-flight', async () => {
    const { server, cache, hold, release } = gated(5);
    const list = new RecordList(cache, {}, 10);
    await list.ensure([0]);
    hold();
    const refresh = list.refresh();
    await flush();
    // The record was created after the refresh's query ran.
    server.rows.push({ id: 'rec_new', fields: {} });
    list.insert('rec_new', 5);
    list.insert('rec_other', 6);
    server.calls.length = 0;
    release();
    await refresh;
    await flush();
    expect(server.calls).toHaveLength(1);
    expect(list.offsetOf('rec_new')).toBe(5);
    expect(list.store.get().total).toBe(6);
  });

  it('refreshes visible pages that were still loading', async () => {
    const { cache, hold, release } = gated(30);
    const list = new RecordList(cache, {}, 10);
    await list.ensure([0]);
    hold();
    const loading = list.ensure([0, 1]);
    const refresh = list.refresh();
    release();
    await Promise.all([loading, refresh]);
    expect([...list.store.get().pages.keys()]).toEqual([0, 1]);
  });
});

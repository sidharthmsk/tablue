import { describe, expect, it, vi } from 'vitest';
import type { ChangeEvent, Field, TableSchema } from '../shared/types.ts';
import { applyEvent, changedFields, linkingTables, type EventDeps } from './events.ts';
import { RecordCache, RecordList } from './stores/records.ts';

function schema(id: string, linksTo: string[] = []): TableSchema {
  const fields: Field[] = linksTo.map((target, i) => ({
    id: `fld_${id}_${i}`, tableId: id, name: `Link ${i}`, type: 'link', options: { linkTableId: target }, primary: false, order: i, broken: false,
  }));
  return { table: { id, projectId: 'prj_1', name: id, order: 0, icon: null }, fields, views: [] };
}

function deps(caches: Record<string, RecordCache>, schemas: Record<string, TableSchema> = {}) {
  return {
    clientId: 'me12345678',
    cache: (table: string) => caches[table],
    schemas: () => schemas,
    loadTable: vi.fn(),
    loadWorkspace: vi.fn(),
    resync: vi.fn(),
  } satisfies EventDeps;
}

const record = (table: string, op: 'insert' | 'update' | 'delete' | 'bulk', ids: string[], client: string | null = null): ChangeEvent =>
  ({ kind: 'record', table, op, ids, client });
const empty = async () => ({ records: [], total: 0, titles: {}, cursor: null });

describe('linkingTables', () => {
  it('finds tables whose link fields point at a table', () => {
    const schemas = { tbl_inv: schema('tbl_inv', ['tbl_cli']), tbl_cli: schema('tbl_cli'), tbl_log: schema('tbl_log', ['tbl_inv']) };
    expect(linkingTables(schemas, 'tbl_cli')).toEqual(['tbl_inv']);
    expect(linkingTables(schemas, 'tbl_log')).toEqual([]);
  });
});

describe('applyEvent', () => {
  it("skips the tab's own record events", () => {
    const cache = new RecordCache('tbl_1', empty);
    const spy = vi.spyOn(cache, 'onRecordEvent');
    applyEvent(record('tbl_1', 'update', ['rec_1'], 'me12345678'), deps({ tbl_1: cache }));
    expect(spy).not.toHaveBeenCalled();
    applyEvent(record('tbl_1', 'update', ['rec_1'], 'other12345'), deps({ tbl_1: cache }));
    expect(spy).toHaveBeenCalledWith('update', ['rec_1']);
  });

  it('applies untagged deletes, including its own, idempotently', async () => {
    const rows = Array.from({ length: 5 }, (_, i) => ({ id: `rec_${i}`, fields: {} }));
    const cache = new RecordCache('tbl_1', async (req) => {
      const offset = req.offset ?? 0;
      return { records: rows.slice(offset, offset + (req.limit ?? 100)), total: 5, titles: {}, cursor: null };
    });
    const list = new RecordList(cache, {}, 10);
    list.attach();
    await list.ensure([0]);
    const d = deps({ tbl_1: cache });
    applyEvent(record('tbl_1', 'delete', ['rec_2']), d);
    applyEvent(record('tbl_1', 'delete', ['rec_2']), d);
    expect(list.store.get().total).toBe(4);
    expect(list.offsetOf('rec_2')).toBeUndefined();
  });

  it('refreshes lists of tables that link to a changed table, except on insert', () => {
    const target = new RecordCache('tbl_cli', empty);
    const linking = new RecordCache('tbl_inv', empty);
    const spy = vi.spyOn(linking, 'scheduleRefresh');
    const d = deps({ tbl_cli: target, tbl_inv: linking }, { tbl_inv: schema('tbl_inv', ['tbl_cli']), tbl_cli: schema('tbl_cli') });
    applyEvent(record('tbl_cli', 'insert', ['rec_9']), d);
    expect(spy).not.toHaveBeenCalled();
    applyEvent(record('tbl_cli', 'update', ['rec_1']), d);
    applyEvent(record('tbl_cli', 'bulk', []), d);
    expect(spy).toHaveBeenCalledTimes(2);
  });

  it('reloads loaded schemas, the workspace, and everything on resync', () => {
    const d = deps({}, { tbl_1: schema('tbl_1') });
    applyEvent({ kind: 'schema', table: 'tbl_1' }, d);
    applyEvent({ kind: 'schema', table: 'tbl_other' }, d);
    applyEvent({ kind: 'workspace' }, d);
    applyEvent({ kind: 'resync' }, d);
    expect(d.loadTable).toHaveBeenCalledTimes(1);
    expect(d.loadTable).toHaveBeenCalledWith('tbl_1');
    expect(d.loadWorkspace).toHaveBeenCalledTimes(1);
    expect(d.resync).toHaveBeenCalledTimes(1);
  });
});

describe('changedFields', () => {
  it('reports tables whose fields changed type, options or set, not names or order', () => {
    const seen = new Map<string, string>();
    const base = schema('tbl_1', ['tbl_2']);
    expect(changedFields(seen, { tbl_1: base })).toEqual([]);
    const renamed = { ...base, fields: base.fields.map((f) => ({ ...f, name: 'Other', order: 5 })), views: [] };
    expect(changedFields(seen, { tbl_1: renamed })).toEqual([]);
    const converted = { ...base, fields: base.fields.map((f) => ({ ...f, type: 'text' as const, options: {} })) };
    expect(changedFields(seen, { tbl_1: converted, tbl_2: schema('tbl_2') })).toEqual(['tbl_1']);
    expect(changedFields(seen, { tbl_1: converted, tbl_2: schema('tbl_2') })).toEqual([]);
  });
});

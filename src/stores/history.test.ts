import { describe, expect, it } from 'vitest';
import { entry, History, MAX_ENTRIES, revert, type Change, type Values } from './history.ts';

const change = (id: string, before: Values, after: Values): Change => ({ id, before, after });

describe('revert', () => {
  const changes = [change('rec_a', { fld_name: 'A', fld_amt: 1 }, { fld_name: 'B', fld_amt: 2 })];

  it('writes the before values on undo and the after values on redo', () => {
    const now = { fld_name: 'B', fld_amt: 2 };
    expect(revert(changes, 'undo', () => now)).toEqual({ updates: [{ id: 'rec_a', fields: { fld_name: 'A', fld_amt: 1 } }], skipped: 0 });
    const back = { fld_name: 'A', fld_amt: 1 };
    expect(revert(changes, 'redo', () => back)).toEqual({ updates: [{ id: 'rec_a', fields: { fld_name: 'B', fld_amt: 2 } }], skipped: 0 });
  });

  it('skips fields changed since', () => {
    const now = { fld_name: 'C', fld_amt: 2 };
    expect(revert(changes, 'undo', () => now)).toEqual({ updates: [{ id: 'rec_a', fields: { fld_amt: 1 } }], skipped: 1 });
  });

  it('drops a record whose every field changed since', () => {
    expect(revert(changes, 'undo', () => ({ fld_name: 'C', fld_amt: 3 }))).toEqual({ updates: [], skipped: 2 });
  });

  it("writes records and fields it can't check", () => {
    expect(revert(changes, 'undo', () => undefined).updates).toEqual([{ id: 'rec_a', fields: { fld_name: 'A', fld_amt: 1 } }]);
    expect(revert(changes, 'undo', () => ({ fld_name: 'B' })).updates).toEqual([{ id: 'rec_a', fields: { fld_name: 'A', fld_amt: 1 } }]);
  });

  it('compares links and nulls by value', () => {
    const links = [change('rec_a', { fld_link: null }, { fld_link: ['rec_x', 'rec_y'] })];
    expect(revert(links, 'undo', () => ({ fld_link: ['rec_x', 'rec_y'] })).skipped).toBe(0);
    expect(revert(links, 'redo', () => ({ fld_link: null })).skipped).toBe(0);
  });
});

describe('History', () => {
  it('puts an entry on the stack once, however many steps it has, and clears redo', () => {
    const h = new History();
    h.redo.push(entry('old'));
    const paste = entry('paste');
    h.add(paste, { kind: 'update', changes: [] });
    h.add(paste, { kind: 'create', records: [] });
    expect(h.undo).toEqual([paste]);
    expect(paste.steps).toHaveLength(2);
    expect(h.redo).toEqual([]);
  });

  it(`keeps the last ${MAX_ENTRIES} entries`, () => {
    const h = new History();
    for (let i = 0; i <= MAX_ENTRIES; i++) h.add(entry(`e${i}`), { kind: 'update', changes: [] });
    expect(h.undo).toHaveLength(MAX_ENTRIES);
    expect(h.undo[0].label).toBe('e1');
  });

  it('renames a record across both stacks', () => {
    const h = new History();
    const created = entry('new record');
    h.add(created, { kind: 'create', records: [{ id: 'rec_old', fields: {} }] });
    const edit = entry('edit');
    h.add(edit, { kind: 'update', changes: [change('rec_old', { f: 1 }, { f: 2 })] });
    h.redo.push(h.undo.pop()!);
    h.rename('rec_old', 'rec_new');
    expect(created.steps[0]).toEqual({ kind: 'create', records: [{ id: 'rec_new', fields: {} }] });
    expect(edit.steps[0]).toMatchObject({ changes: [{ id: 'rec_new' }] });
  });
});

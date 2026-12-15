import { describe, expect, it } from 'vitest';
import type { Project, Table } from '../../shared/types.ts';
import { effectiveAccess, liveGrants, preview, resolve, setGrant, summary } from './tokenAccess.ts';

const projects: Project[] = [
  { id: 'prj_s', name: 'Sales', color: 'blue', order: 1, icon: null },
  { id: 'prj_h', name: 'Hiring', color: 'green', order: 2, icon: null },
];
const tables: Table[] = [
  { id: 'tbl_c', projectId: 'prj_s', name: 'Clients', order: 1, icon: null },
  { id: 'tbl_i', projectId: 'prj_s', name: 'Invoices', order: 2, icon: null },
  { id: 'tbl_p', projectId: 'prj_s', name: 'Payroll', order: 3, icon: null },
  { id: 'tbl_r', projectId: 'prj_h', name: 'Roles', order: 1, icon: null },
];
const names = (ts: Table[]) => ts.map((t) => t.name);

describe('resolve', () => {
  it('lets a table grant override its project', () => {
    expect(resolve('read', 'write')).toBe('write');
    expect(resolve('delete', 'read')).toBe('read');
    expect(resolve('write', undefined)).toBe('write');
    expect(resolve(undefined, 'read')).toBe('read');
  });
  it('lets a deny win either way, and denies what nobody granted', () => {
    expect(resolve('delete', 'none')).toBe('none');
    expect(resolve('none', 'delete')).toBe('none');
    expect(resolve(undefined, undefined)).toBe('none');
  });
});

describe('effectiveAccess and preview', () => {
  const access = {
    scope: 'write' as const,
    restricted: true,
    grants: [
      { projectId: 'prj_s', level: 'write' as const },
      { tableId: 'tbl_c', level: 'read' as const },
      { tableId: 'tbl_i', level: 'delete' as const },
      { tableId: 'tbl_p', level: 'none' as const },
      { projectId: 'prj_h', level: 'none' as const },
      { tableId: 'tbl_r', level: 'read' as const },
    ],
  };
  it('works out each table and says where its level comes from', () => {
    const rows = effectiveAccess(access, tables, true);
    expect(rows.map((r) => [r.table.name, r.level, r.source])).toEqual([
      ['Clients', 'read', 'table'],
      ['Invoices', 'delete', 'table'],
      ['Payroll', 'none', 'table'],
      ['Roles', 'none', 'project'],
    ]);
  });
  it('lists what the token can read, write and delete', () => {
    const p = preview(effectiveAccess(access, tables, true));
    expect(names(p.read)).toEqual(['Clients', 'Invoices']);
    expect(names(p.write)).toEqual(['Invoices']);
    expect(names(p.delete)).toEqual(['Invoices']);
    expect(names(p.hidden)).toEqual(['Payroll', 'Roles']);
  });
  it('drops delete when the server has it off', () => {
    const p = preview(effectiveAccess(access, tables, false));
    expect(names(p.delete)).toEqual([]);
    expect(names(p.write)).toEqual(['Invoices']);
  });
  it('gives whole-workspace tokens every table', () => {
    const p = preview(effectiveAccess({ scope: 'read', restricted: false, grants: [] }, tables, true));
    expect(names(p.read)).toHaveLength(4);
    expect(p.write).toEqual([]);
    const w = preview(effectiveAccess({ scope: 'write', restricted: false, grants: access.grants }, tables, true));
    expect(names(w.delete)).toHaveLength(4);
  });
});

describe('summary', () => {
  it('sums up a token in a line', () => {
    expect(summary({ scope: 'read', restricted: false, grants: [] }, tables, true)).toBe('Whole workspace · read only');
    expect(summary({ scope: 'write', restricted: false, grants: [] }, tables, false)).toBe('Whole workspace · read and write');
    expect(summary({ scope: 'write', restricted: true, grants: [] }, tables, true)).toBe('No tables');
    expect(
      summary({ scope: 'write', restricted: true, grants: [{ projectId: 'prj_s', level: 'write' }, { tableId: 'tbl_c', level: 'read' }] }, tables, true),
    ).toBe('3 tables: 2 write, 1 read');
  });
});

describe('setGrant and liveGrants', () => {
  it('sets, replaces and removes one grant', () => {
    let g = setGrant([], { projectId: 'prj_s' }, 'read');
    g = setGrant(g, { tableId: 'tbl_c' }, 'none');
    g = setGrant(g, { projectId: 'prj_s' }, 'write');
    expect(g).toEqual([{ tableId: 'tbl_c', level: 'none' }, { projectId: 'prj_s', level: 'write' }]);
    expect(setGrant(g, { tableId: 'tbl_c' }, null)).toEqual([{ projectId: 'prj_s', level: 'write' }]);
  });
  it('drops grants on deleted projects and tables', () => {
    expect(liveGrants([{ projectId: 'prj_gone', level: 'read' }, { tableId: 'tbl_c', level: 'read' }, { tableId: 'tbl_gone', level: 'none' }], projects, tables)).toEqual([
      { tableId: 'tbl_c', level: 'read' },
    ]);
  });
});

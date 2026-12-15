import { describe, expect, it } from 'vitest';
import type { Workspace } from '../../../shared/types.ts';
import { filterTree, matchRanges } from './filterTree.ts';

const ws = {
  projects: [
    { id: 'sales', name: 'Sales' },
    { id: 'hiring', name: 'Hiring' },
    { id: 'ops', name: 'Ops' },
  ],
  tables: [
    { id: 'invoices', name: 'Invoices', projectId: 'sales' },
    { id: 'clients', name: 'Clients', projectId: 'sales' },
    { id: 'candidates', name: 'Candidates', projectId: 'hiring' },
    { id: 'interviews', name: 'Interviews', projectId: 'hiring' },
    { id: 'incidents', name: 'Incidents', projectId: 'ops' },
  ],
  views: [
    { id: 'grid', tableId: 'invoices', name: 'Grid', type: 'grid' },
    { id: 'unpaid', tableId: 'invoices', name: 'Unpaid', type: 'grid' },
    { id: 'pipeline', tableId: 'candidates', name: 'Pipeline', type: 'kanban' },
    { id: 'inbox', tableId: 'incidents', name: 'Inbox', type: 'grid' },
  ],
  apps: [
    { id: 'interview-board', name: 'Interview board', projectId: 'hiring' },
    { id: 'incident-desk', name: 'Incident desk', projectId: 'ops' },
  ],
  users: [],
  favorites: [],
} as unknown as Workspace;

const names = (q: string) => filterTree(ws, q).projects.map((p) => ({
  project: p.project.name,
  apps: p.apps.map((a) => a.name),
  tables: p.tables.map((t) => ({ table: t.table.name, views: t.views.map((v) => v.name) })),
}));

describe('filterTree', () => {
  it('a matching project name shows everything it holds', () => {
    const result = filterTree(ws, 'sales');
    expect(result.projects).toHaveLength(1);
    expect(result.projects[0].all).toBe(true);
    expect(result.projects[0].apps).toEqual([]);
    expect(result.projects[0].tables.map((t) => t.table.name)).toEqual(['Invoices', 'Clients']);
    expect(result.count).toBe(2);
  });

  it('matches tables and apps by name and hides projects with nothing matching', () => {
    expect(names('in')).toEqual([
      { project: 'Sales', apps: [], tables: [{ table: 'Invoices', views: [] }] },
      { project: 'Hiring', apps: ['Interview board'], tables: [{ table: 'Interviews', views: [] }] },
      { project: 'Ops', apps: ['Incident desk'], tables: [{ table: 'Incidents', views: [] }] },
    ]);
  });

  it('leaves out a view whose match is inside a word, not at its start', () => {
    expect(names('in').find((p) => p.project === 'Hiring')?.tables).toEqual([
      { table: 'Interviews', views: [] },
    ]);
  });

  it('keeps a table whose view matches, and shows only that view', () => {
    const result = filterTree(ws, 'unpaid');
    expect(result.projects).toHaveLength(1);
    expect(result.projects[0].tables).toEqual([
      { table: expect.objectContaining({ name: 'Invoices' }), views: [expect.objectContaining({ name: 'Unpaid' })] },
    ]);
    expect(result.count).toBe(2);
  });

  it('requires every word, in any order, across the name and its project', () => {
    const result = filterTree(ws, 'sales cli');
    expect(result.projects).toHaveLength(1);
    expect(result.projects[0].project.name).toBe('Sales');
    expect(result.projects[0].tables.map((t) => t.table.name)).toEqual(['Clients']);
  });

  it('is case-insensitive', () => {
    expect(names('IN')).toEqual(names('in'));
  });

  it('has no projects and counts nothing when nothing matches', () => {
    expect(filterTree(ws, 'zzz')).toEqual({ projects: [], count: 0 });
  });

  it('counts apps, tables and views, not projects', () => {
    const result = filterTree(ws, 'in');
    expect(result.count).toBe(5);
  });

  it('a blank query returns the whole tree', () => {
    const result = filterTree(ws, '  ');
    expect(result.projects).toHaveLength(3);
    expect(result.count).toBe(5 + 4 + 2);
  });
});

describe('matchRanges', () => {
  it('finds every word, merged and in order', () => {
    expect(matchRanges('Interview board', 'in')).toEqual([[0, 2]]);
    expect(matchRanges('Invoices', 'in ce')).toEqual([[0, 2], [5, 7]]);
    expect(matchRanges('Invoices', 'zzz')).toEqual([]);
  });
});

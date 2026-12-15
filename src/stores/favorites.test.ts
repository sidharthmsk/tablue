import { describe, expect, it } from 'vitest';
import type { Workspace } from '../../shared/types.ts';
import { resolveFavorites } from './favorites.ts';

const ws = (favorites: string[]): Workspace => ({
  projects: [{ id: 'prj_a', name: 'Clients', color: 'blue', order: 0, icon: null }],
  tables: [{ id: 'tbl_a', projectId: 'prj_a', name: 'Invoices', order: 0, icon: null }],
  views: [{ id: 'viw_a', tableId: 'tbl_a', name: 'Unpaid', type: 'kanban', icon: null }],
  apps: [{ id: 'app_a', projectId: 'prj_a', name: 'Dashboard', description: '', currentVersion: 1, order: 0, icon: null }],
  users: [],
  favorites,
  search: 'off',
});

describe('resolveFavorites', () => {
  it('keeps the starred order and links each kind to its page', () => {
    const got = resolveFavorites(ws(['app_a', 'viw_a', 'tbl_a']));
    expect(got.map((f) => [f.kind, f.name, f.href, f.project?.name])).toEqual([
      ['app', 'Dashboard', '/a/app_a', 'Clients'],
      ['view', 'Unpaid', '/t/tbl_a/viw_a', 'Clients'],
      ['table', 'Invoices', '/t/tbl_a', 'Clients'],
    ]);
  });

  it('drops favorites whose item is gone', () => {
    expect(resolveFavorites(ws(['tbl_gone', 'tbl_a'])).map((f) => f.id)).toEqual(['tbl_a']);
    expect(resolveFavorites(null)).toEqual([]);
  });
});

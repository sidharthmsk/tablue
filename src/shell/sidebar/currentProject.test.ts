import { describe, expect, it } from 'vitest';
import type { Workspace } from '../../../shared/types.ts';
import { currentProject } from './currentProject.ts';

const ws = {
  projects: [{ id: 'p1' }, { id: 'p2' }],
  tables: [{ id: 't1', projectId: 'p1' }, { id: 't2', projectId: 'p2' }],
  apps: [{ id: 'a1', projectId: 'p2' }],
  views: [], users: [], favorites: [],
} as unknown as Workspace;
const empty = { ...ws, projects: [], tables: [], apps: [] } as Workspace;

describe('currentProject', () => {
  it('is the project of the open table, app or diagram', () => {
    expect(currentProject({ name: 'table', tableId: 't2', viewId: null, recordId: null }, ws, 'p1')).toBe('p2');
    expect(currentProject({ name: 'app', appId: 'a1', record: null }, ws, 'p1')).toBe('p2');
    expect(currentProject({ name: 'diagram', projectId: 'p2' }, ws, 'p1')).toBe('p2');
  });
  it('is the last project elsewhere', () => {
    expect(currentProject({ name: 'home' }, ws, 'p2')).toBe('p2');
  });
  it('falls through a deleted last project to the first', () => {
    expect(currentProject({ name: 'home' }, ws, 'gone')).toBe('p1');
    expect(currentProject({ name: 'home' }, ws, null)).toBe('p1');
  });
  it('keeps the last project while a just-created table is not in the workspace yet', () => {
    expect(currentProject({ name: 'table', tableId: 'new', viewId: null, recordId: null }, ws, 'p2')).toBe('p2');
  });
  it('is null for an empty workspace', () => {
    expect(currentProject({ name: 'home' }, empty, 'p1')).toBeNull();
  });
});

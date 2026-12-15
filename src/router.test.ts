import { describe, expect, it } from 'vitest';
import { matchRoute } from './router.ts';

describe('matchRoute', () => {
  it.each([
    ['/', { name: 'home' }],
    ['/settings', { name: 'settings', section: null }],
    ['/settings/', { name: 'settings', section: null }],
    ['/settings/appearance', { name: 'settings', section: 'appearance' }],
    ['/settings/agents', { name: 'settings', section: 'agents' }],
    ['/settings/nope', { name: 'notFound' }],
    ['/settings/a/b', { name: 'notFound' }],
    ['/t/tbl_a1', { name: 'table', tableId: 'tbl_a1', viewId: null, recordId: null }],
    ['/t/tbl_a1/viw_b2', { name: 'table', tableId: 'tbl_a1', viewId: 'viw_b2', recordId: null }],
    ['/a/app_1', { name: 'app', appId: 'app_1', record: null }],
    ['/p/prj_1/diagram', { name: 'diagram', projectId: 'prj_1' }],
    ['/p/prj_1', { name: 'notFound' }],
    ['/f/tok123', { name: 'form', token: 'tok123' }],
    ['/login', { name: 'login' }],
    ['/setup', { name: 'setup' }],
    ['/invite/abc-_9', { name: 'invite', token: 'abc-_9' }],
    ['/nope', { name: 'notFound' }],
    ['/t/100%', { name: 'notFound' }],
    ['/t/a/b/c', { name: 'notFound' }],
  ])('%s', (path, route) => {
    expect(matchRoute(path)).toEqual(route);
  });

  it('reads ?record= on table routes', () => {
    expect(matchRoute('/t/tbl_a1/viw_b2', '?record=rec_c3')).toEqual({
      name: 'table',
      tableId: 'tbl_a1',
      viewId: 'viw_b2',
      recordId: 'rec_c3',
    });
  });

  it('decodes path segments', () => {
    expect(matchRoute('/invite/a%2Fb')).toEqual({ name: 'invite', token: 'a/b' });
  });
});

import { describe, expect, it } from 'vitest';
import { addRecent, parseRecents, type Recent } from './recent.ts';

describe('parseRecents', () => {
  it('migrates the old array of table ids', () => {
    expect(parseRecents(['t1', 't2'])).toEqual([
      { kind: 'table', id: 't1' },
      { kind: 'table', id: 't2' },
    ]);
  });

  it('reads the new entries and mixed old ones', () => {
    expect(parseRecents([{ kind: 'view', id: 'v1' }, 't1', { kind: 'app', id: 'a1' }])).toEqual([
      { kind: 'view', id: 'v1' },
      { kind: 'table', id: 't1' },
      { kind: 'app', id: 'a1' },
    ]);
  });

  it('drops malformed entries and anything that is not a list', () => {
    expect(parseRecents([{ kind: 'nope', id: 'x' }, { kind: 'app' }, null, 4, { kind: 'app', id: 'a1' }])).toEqual([
      { kind: 'app', id: 'a1' },
    ]);
    expect(parseRecents({ kind: 'app', id: 'a1' })).toEqual([]);
  });

  it('dedupes, keeping the first (newest) entry', () => {
    expect(parseRecents([{ kind: 'view', id: 'v1' }, 't1', { kind: 'view', id: 'v1' }, 't1'])).toEqual([
      { kind: 'view', id: 'v1' },
      { kind: 'table', id: 't1' },
    ]);
  });
});

describe('addRecent', () => {
  const list: Recent[] = [{ kind: 'app', id: 'a1' }, { kind: 'table', id: 't1' }];

  it('puts the newest first and moves a repeated item up', () => {
    expect(addRecent(list, { kind: 'table', id: 't1' })).toEqual([
      { kind: 'table', id: 't1' },
      { kind: 'app', id: 'a1' },
    ]);
  });

  it('keeps the list to its maximum', () => {
    const full = Array.from({ length: 20 }, (_, i): Recent => ({ kind: 'table', id: `t${i}` }));
    const next = addRecent(full, { kind: 'view', id: 'v1' });
    expect(next).toHaveLength(20);
    expect(next[0]).toEqual({ kind: 'view', id: 'v1' });
    expect(next.at(-1)).toEqual({ kind: 'table', id: 't18' });
  });
});

import { describe, expect, it } from 'vitest';
import { tick, tickedState } from './selection.ts';

describe('tick', () => {
  it('ticks and unticks a span', () => {
    const { next } = tick(new Set(['a']), ['b', 'c'], true);
    expect([...next]).toEqual(['a', 'b', 'c']);
    expect([...tick(next, ['a', 'c'], false).next]).toEqual(['b']);
  });

  it('stops at the cap and says so', () => {
    const { next, capped } = tick(new Set(['a']), ['a', 'b', 'c', 'd'], true, 3);
    expect([...next]).toEqual(['a', 'b', 'c']);
    expect(capped).toBe(true);
  });

  it('is not capped when the ticked rows were already in', () => {
    expect(tick(new Set(['a', 'b']), ['a', 'b'], true, 2).capped).toBe(false);
  });
});

describe('tickedState', () => {
  it('reads none, some and all', () => {
    expect(tickedState(0, 5)).toBe('none');
    expect(tickedState(2, 5)).toBe('some');
    expect(tickedState(5, 5)).toBe('all');
    expect(tickedState(2, null)).toBe('some');
  });
});

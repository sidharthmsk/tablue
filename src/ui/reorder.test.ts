import { describe, expect, it } from 'vitest';
import { applyMove, dropAt, isNoop, landing, rowsMovable, step, type Span } from './reorder.ts';

const spans: Span[] = [
  { id: 'a', start: 0, end: 100 },
  { id: 'b', start: 100, end: 200 },
  { id: 'c', start: 200, end: 300 },
];

describe('dropAt', () => {
  it('drops before the first item whose middle is past the pointer', () => {
    expect(dropAt(spans, 10)).toEqual({ body: { before: 'a' }, marker: { id: 'a', side: 'before' } });
    expect(dropAt(spans, 60)).toEqual({ body: { before: 'b' }, marker: { id: 'b', side: 'before' } });
    expect(dropAt(spans, 249)).toEqual({ body: { before: 'c' }, marker: { id: 'c', side: 'before' } });
  });
  it('drops after the last item past its middle, even far beyond it', () => {
    expect(dropAt(spans, 251)).toEqual({ body: { after: 'c' }, marker: { id: 'c', side: 'after' } });
    expect(dropAt(spans, 5000)).toEqual({ body: { after: 'c' }, marker: { id: 'c', side: 'after' } });
  });
  it('has nowhere to drop without other items', () => {
    expect(dropAt([], 10)).toBeNull();
  });
});

describe('isNoop', () => {
  it('spots a drop next to the neighbor the item already has', () => {
    expect(isNoop({ before: 'c' }, 'a', 'c')).toBe(true);
    expect(isNoop({ after: 'a' }, 'a', 'c')).toBe(true);
    expect(isNoop({ before: 'a' }, 'a', 'c')).toBe(false);
    expect(isNoop({ after: 'c' }, 'a', 'c')).toBe(false);
    expect(isNoop({ before: 'x' }, undefined, undefined)).toBe(false);
  });
});

describe('applyMove', () => {
  const ids = ['a', 'b', 'c', 'd'];
  it('puts the item next to its anchor', () => {
    expect(applyMove(ids, 'd', { before: 'a' })).toEqual(['d', 'a', 'b', 'c']);
    expect(applyMove(ids, 'a', { after: 'c' })).toEqual(['b', 'c', 'a', 'd']);
    expect(applyMove(ids, 'b', { after: 'd' })).toEqual(['a', 'c', 'd', 'b']);
  });
  it('moves to the end without an anchor', () => {
    expect(applyMove(ids, 'a', {})).toEqual(['b', 'c', 'd', 'a']);
  });
  it('anchors on items it skips, like hidden fields', () => {
    // Moving among visible fields [a, c, d] sends anchors that are in the full list too.
    expect(applyMove(ids, 'd', { after: 'a' })).toEqual(['a', 'd', 'b', 'c']);
  });
  it('changes nothing for an unknown item or anchor', () => {
    expect(applyMove(ids, 'x', { before: 'a' })).toEqual(ids);
    expect(applyMove(ids, 'a', { before: 'x' })).toEqual(ids);
  });
});

describe('step', () => {
  const ids = ['a', 'b', 'c'];
  it('moves one place either way', () => {
    expect(step(ids, 'b', -1)).toEqual({ before: 'a' });
    expect(step(ids, 'b', 1)).toEqual({ after: 'c' });
    expect(applyMove(ids, 'b', step(ids, 'b', 1)!)).toEqual(['a', 'c', 'b']);
  });
  it('stops at the ends', () => {
    expect(step(ids, 'a', -1)).toBeNull();
    expect(step(ids, 'c', 1)).toBeNull();
    expect(step(ids, 'x', 1)).toBeNull();
  });
});

describe('landing', () => {
  it('counts the new offset without the moved record', () => {
    // [r0 r1 r2 r3 r4]: r1 before r3 → [r0 r2 r1 r3 r4], offset 2.
    expect(landing(1, 3, 'before')).toBe(2);
    // r1 after r3 → [r0 r2 r3 r1 r4], offset 3.
    expect(landing(1, 3, 'after')).toBe(3);
    // r3 before r1 → [r0 r3 r1 r2 r4], offset 1.
    expect(landing(3, 1, 'before')).toBe(1);
    // r3 after r0 → offset 1.
    expect(landing(3, 0, 'after')).toBe(1);
  });
});

describe('rowsMovable', () => {
  it('lets rows move only in the table order', () => {
    expect(rowsMovable({ sort: [], group: null }, false)).toBe(true);
    expect(rowsMovable({ sort: [{ field: 'f', dir: 'asc' }], group: null }, false)).toBe(false);
    expect(rowsMovable({ sort: [], group: 'f' }, true)).toBe(false);
  });
});

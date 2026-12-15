import { describe, expect, it } from 'vitest';
import { clampRange, contains, isSingle, planPaste, rectOf, single, step } from './range.ts';

describe('ranges', () => {
  it('normalizes to a rectangle whichever way it was dragged', () => {
    const r = { anchor: { v: 5, col: 3 }, focus: { v: 2, col: 1 } };
    expect(rectOf(r)).toEqual({ top: 2, bottom: 5, left: 1, right: 3 });
    expect(contains(rectOf(r), { v: 4, col: 1 })).toBe(true);
    expect(contains(rectOf(r), { v: 6, col: 1 })).toBe(false);
    expect(isSingle(r)).toBe(false);
    expect(isSingle(single({ v: 1, col: 1 }))).toBe(true);
  });

  it('clamps to the grid when rows go away', () => {
    const r = { anchor: { v: 1, col: 0 }, focus: { v: 9, col: 4 } };
    expect(clampRange(r, 5, 3)).toEqual({ anchor: { v: 1, col: 0 }, focus: { v: 4, col: 2 } });
    expect(clampRange(r, 20, 5)).toBe(r);
    expect(clampRange(r, 0, 5)).toBeNull();
  });

  it('steps down, and right and left wrapping at row ends', () => {
    expect(step({ v: 0, col: 1 }, 'down', 3, 3)).toEqual({ v: 1, col: 1 });
    expect(step({ v: 2, col: 1 }, 'down', 3, 3)).toEqual({ v: 2, col: 1 });
    expect(step({ v: 0, col: 1 }, 'down', 0, 3)).toEqual({ v: 0, col: 1 });
    expect(step({ v: 0, col: 2 }, 'right', 3, 3)).toEqual({ v: 1, col: 0 });
    expect(step({ v: 2, col: 2 }, 'right', 3, 3)).toEqual({ v: 2, col: 2 });
    expect(step({ v: 1, col: 0 }, 'left', 3, 3)).toEqual({ v: 0, col: 2 });
  });
});

describe('planPaste', () => {
  const at = (v: number, col: number) => ({ top: v, bottom: v, left: col, right: col });

  it('pastes from the top-left cell and leaves missing cells alone', () => {
    expect(planPaste(at(2, 1), [['a', 'b'], ['c']], 10, 5, true)).toEqual({
      top: 2, left: 1, rows: [['a', 'b'], ['c', null]], newRows: 0, clipped: false,
    });
  });

  it('fills a larger selection with a single value', () => {
    expect(planPaste({ top: 0, bottom: 1, left: 0, right: 1 }, [['x']], 10, 5, true).rows).toEqual([['x', 'x'], ['x', 'x']]);
  });

  it('adds rows past the end and cuts columns past the last', () => {
    const plan = planPaste(at(8, 3), [['a', 'b', 'c'], ['d', 'e', 'f'], ['g', 'h', 'i']], 10, 5, true);
    expect(plan.rows).toEqual([['a', 'b'], ['d', 'e'], ['g', 'h']]);
    expect(plan.newRows).toBe(1);
    expect(plan.clipped).toBe(true);
  });

  it('stops at the last row when it may not add rows', () => {
    const plan = planPaste(at(8, 0), [['a'], ['b'], ['c']], 10, 5, false);
    expect(plan.rows).toEqual([['a'], ['b']]);
    expect(plan.newRows).toBe(0);
    expect(plan.clipped).toBe(true);
  });

  it('touches at most 1,000 rows', () => {
    const clip = Array.from({ length: 1500 }, (_, i) => [String(i)]);
    const plan = planPaste(at(0, 0), clip, 10, 5, true);
    expect(plan.rows).toHaveLength(1000);
    expect(plan.newRows).toBe(990);
    expect(plan.clipped).toBe(true);
  });
});

import { describe, expect, it } from 'vitest';
import { computeLayout, gridDensity, gridMetrics, type Item } from './layout.ts';

const offsets = (items: Item[]) => items.flatMap((i) => (i.kind === 'row' ? [i.offset] : []));

describe('an ungrouped grid', () => {
  const layout = computeLayout([{ count: 1000, collapsed: false }], 35, false);

  it('is as tall as its rows', () => {
    expect(layout.height).toBe(35000);
    expect(layout.rows).toBe(1000);
    expect(layout.headers).toBe(0);
  });

  it('lists the rows overlapping a range', () => {
    expect(offsets(layout.itemsIn(0, 100))).toEqual([0, 1, 2]);
    expect(offsets(layout.itemsIn(350, 420))).toEqual([10, 11]);
    expect(offsets(layout.itemsIn(-500, 50))).toEqual([0, 1]);
    expect(offsets(layout.itemsIn(34900, 99999))).toEqual([997, 998, 999]);
  });

  it('finds a row by its visual index', () => {
    expect(layout.row(10)).toEqual({ offset: 10, index: 10, group: 0, top: 350 });
  });

  it('finds the visual row of a record offset', () => {
    expect(layout.visual(10)).toBe(10);
    expect(layout.visual(1000)).toBeNull();
  });

  it('has nothing to show when empty', () => {
    expect(computeLayout([{ count: 0, collapsed: false }], 35, false).itemsIn(0, 1000)).toEqual([]);
  });
});

describe('a grouped grid', () => {
  // Group 0: header at 0, rows at 32 and 67. Group 1: collapsed, header at 102.
  // Group 2: header at 134, one row at 166.
  const layout = computeLayout(
    [
      { count: 2, collapsed: false },
      { count: 3, collapsed: true },
      { count: 1, collapsed: false },
    ],
    35,
    true,
  );

  it('adds a header per group and skips collapsed rows', () => {
    expect(layout.height).toBe(201);
    expect(layout.rows).toBe(3);
    expect(layout.headers).toBe(3);
  });

  it('places headers and rows', () => {
    expect(layout.itemsIn(0, 1000)).toEqual([
      { kind: 'group', group: 0, v: 0, top: 0 },
      { kind: 'row', v: 0, offset: 0, index: 0, group: 0, top: 32 },
      { kind: 'row', v: 1, offset: 1, index: 1, group: 0, top: 67 },
      { kind: 'group', group: 1, v: 2, top: 102 },
      { kind: 'group', group: 2, v: 2, top: 134 },
      { kind: 'row', v: 2, offset: 5, index: 0, group: 2, top: 166 },
    ]);
  });

  it('lists only what overlaps a range', () => {
    expect(layout.itemsIn(120, 160).map((i) => i.kind === 'group' && i.group)).toEqual([1, 2]);
  });

  it('keeps record offsets past collapsed groups', () => {
    expect(layout.row(2)).toEqual({ offset: 5, index: 0, group: 2, top: 166 });
    expect(layout.row(1)).toEqual({ offset: 1, index: 1, group: 0, top: 67 });
  });

  it('finds visual rows, and none inside a collapsed group', () => {
    expect(layout.visual(1)).toBe(1);
    expect(layout.visual(3)).toBeNull();
    expect(layout.visual(5)).toBe(2);
    expect(layout.visual(6)).toBeNull();
  });
});

describe('gridDensity', () => {
  it('uses the saved density when search has no file-text snippets', () => {
    expect(gridDensity('short', false, false)).toBe('short');
    expect(gridDensity('short', true, false)).toBe('short');
    expect(gridDensity('medium', true, false)).toBe('medium');
    expect(gridDensity('tall', true, false)).toBe('tall');
  });

  it('uses tall rows when search has file-text snippets', () => {
    expect(gridDensity('short', true, true)).toBe('tall');
    expect(gridDensity('medium', true, true)).toBe('tall');
    expect(gridDensity('tall', true, true)).toBe('tall');
  });
});

describe('gridMetrics', () => {
  it('is the design size at scale 1', () => {
    expect(gridMetrics(1)).toEqual({ header: 27, group: 32, footer: 28, rows: { short: 30, medium: 38, tall: 55 } });
  });

  it('grows rows more slowly than the text, so a dense table stays dense', () => {
    // 16 px text: type is 1.23× the design, rows only 1.10×.
    expect(gridMetrics(16 / 13)).toEqual({ header: 30, group: 35, footer: 31, rows: { short: 33, medium: 42, tall: 61 } });
    // 19 px text: the damping stops at 1.14×, well short of the old 1:1 scaling (51/82/129).
    expect(gridMetrics(19 / 13).rows).toEqual({ short: 34, medium: 43, tall: 63 });
  });
});

describe('a grouped grid with taller group headers', () => {
  it('uses the group height it is given', () => {
    const layout = computeLayout([{ count: 2, collapsed: false }, { count: 1, collapsed: false }], 10, true, 50);
    expect(layout.height).toBe(50 + 20 + 50 + 10);
  });
});

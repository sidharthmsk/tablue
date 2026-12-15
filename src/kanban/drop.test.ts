import { describe, expect, it } from 'vitest';
import type { Choice } from '../../shared/types.ts';
import { indexAt, keyTarget, moveChoice, nextColor, placementAt } from './drop.ts';

describe('indexAt', () => {
  it('counts the items whose middle is above the pointer', () => {
    expect(indexAt([], 50)).toBe(0);
    expect(indexAt([10, 30, 50], 5)).toBe(0);
    expect(indexAt([10, 30, 50], 31)).toBe(2);
    expect(indexAt([10, 30, 50], 99)).toBe(3);
  });
});

describe('placementAt', () => {
  it('goes after the card above, before the first card, or to the end of an empty column', () => {
    expect(placementAt(['a', 'b'], 1)).toEqual({ after: 'a' });
    expect(placementAt(['a', 'b'], 2)).toEqual({ after: 'b' });
    expect(placementAt(['a', 'b'], 0)).toEqual({ before: 'a' });
    expect(placementAt([], 0)).toEqual({});
  });
});

describe('keyTarget', () => {
  const sizes = [2, 0, 5];
  it('moves up and down within a column, stopping at its ends', () => {
    expect(keyTarget(sizes, { col: 0, index: 1 }, 'ArrowUp')).toEqual({ col: 0, index: 0 });
    expect(keyTarget(sizes, { col: 0, index: 0 }, 'ArrowUp')).toBeNull();
    expect(keyTarget(sizes, { col: 0, index: 2 }, 'ArrowDown')).toBeNull();
    expect(keyTarget(sizes, { col: 2, index: 4 }, 'ArrowDown')).toEqual({ col: 2, index: 5 });
  });
  it('moves across columns, keeping the position where it fits', () => {
    expect(keyTarget(sizes, { col: 0, index: 2 }, 'ArrowRight')).toEqual({ col: 1, index: 0 });
    expect(keyTarget(sizes, { col: 1, index: 0 }, 'ArrowRight')).toEqual({ col: 2, index: 0 });
    expect(keyTarget(sizes, { col: 2, index: 4 }, 'ArrowLeft')).toEqual({ col: 1, index: 0 });
    expect(keyTarget(sizes, { col: 0, index: 1 }, 'ArrowLeft')).toBeNull();
    expect(keyTarget(sizes, { col: 2, index: 1 }, 'ArrowRight')).toBeNull();
    expect(keyTarget(sizes, { col: 0, index: 1 }, 'Enter')).toBeNull();
  });
});

const c = (id: string, color: Choice['color'] = 'blue'): Choice => ({ id, name: id, color });

describe('moveChoice', () => {
  const abc = [c('a'), c('b'), c('c')];
  it('puts the choice before another, or last', () => {
    expect(moveChoice(abc, 'c', 'a').map((x) => x.id)).toEqual(['c', 'a', 'b']);
    expect(moveChoice(abc, 'a', 'c').map((x) => x.id)).toEqual(['b', 'a', 'c']);
    expect(moveChoice(abc, 'a', null).map((x) => x.id)).toEqual(['b', 'c', 'a']);
  });
  it('changes nothing for unknown IDs', () => {
    expect(moveChoice(abc, 'x', 'a')).toBe(abc);
    expect(moveChoice(abc, 'a', 'x')).toBe(abc);
  });
});

describe('nextColor', () => {
  it('takes the first unused color, then cycles', () => {
    expect(nextColor([])).toBe('blue');
    expect(nextColor([c('a', 'blue'), c('b', 'orange')])).toBe('green');
    const all = (['blue', 'green', 'orange', 'purple', 'red', 'yellow'] as const).map((col, i) => c(String(i), col));
    expect(nextColor(all)).toBe('blue');
    expect(nextColor([...all, c('x')])).toBe('green');
  });
});

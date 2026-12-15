import { describe, expect, it } from 'vitest';
import { linkColor } from './linkColor.ts';

describe('linkColor', () => {
  it('gives a record the same color every time', () => {
    expect(linkColor('rec_a1B2c3')).toBe(linkColor('rec_a1B2c3'));
  });

  it('spreads records across the select palette, never gray', () => {
    const ids = Array.from({ length: 600 }, (_, i) => `rec_${i.toString(36).padStart(6, '0')}`);
    const counts = new Map<string, number>();
    for (const id of ids) counts.set(linkColor(id), (counts.get(linkColor(id)) ?? 0) + 1);
    expect([...counts.keys()].sort()).toEqual(['blue', 'green', 'orange', 'purple', 'red', 'yellow']);
    for (const n of counts.values()) expect(n).toBeGreaterThan(60);
  });

  it('tells apart IDs that differ by one character', () => {
    const colors = new Set(['rec_aaaaaa', 'rec_aaaaab', 'rec_aaaaac', 'rec_aaaaad'].map(linkColor));
    expect(colors.size).toBeGreaterThan(1);
  });
});

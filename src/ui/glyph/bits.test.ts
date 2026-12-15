import { describe, expect, it } from 'vitest';
import { cells, cycleCell, defaultProjectGlyph, glyphOf, LOGO, normalizeBits, PRESETS, TABLE_GLYPH, VIEW_GLYPHS } from './bits.ts';

describe('normalizeBits', () => {
  it('accepts slashes and spaces', () => {
    expect(normalizeBits('111/010/010')).toBe('111010010');
    expect(normalizeBits(' 000 112 111 ')).toBe('000112111');
  });
  it('rejects wrong length, other digits and all-dim', () => {
    for (const bad of ['', '11101001', '1110100101', '111/010/013', 'abc/def/ghi', '000/000/000']) {
      expect(normalizeBits(bad)).toBeNull();
    }
  });
});

describe('cells', () => {
  it('reads row by row', () => {
    expect(cells('000112111')).toEqual([0, 0, 0, 1, 1, 2, 1, 1, 1]);
  });
});

describe('cycleCell', () => {
  it('goes dim, lit, accent, dim', () => {
    expect(cycleCell('100000000', 1)).toBe('110000000');
    expect(cycleCell('110000000', 1)).toBe('120000000');
    expect(cycleCell('120000000', 1)).toBe('100000000');
  });
  it('will not switch off the last lit cell', () => {
    expect(cycleCell('200000000', 0)).toBe('200000000');
  });
});

describe('defaults', () => {
  it('has the approved logo, table and view glyphs', () => {
    expect(LOGO).toBe('111010010');
    expect(TABLE_GLYPH).toBe('100110111');
    expect(VIEW_GLYPHS).toEqual({
      grid: '111111111', kanban: '101101101', calendar: '000112111', gallery: '101000101',
      list: '010010010', form: '111000011',
    });
  });
  it('has 18 valid, distinct presets starting with Finance', () => {
    expect(PRESETS).toHaveLength(18);
    expect(new Set(PRESETS).size).toBe(18);
    expect(PRESETS.every((p) => normalizeBits(p) === p)).toBe(true);
    expect(PRESETS[0]).toBe('111110100');
  });
  it('gives a new project the first preset nobody uses', () => {
    expect(defaultProjectGlyph([])).toBe(PRESETS[0]);
    expect(defaultProjectGlyph([PRESETS[0], PRESETS[1]])).toBe(PRESETS[2]);
    expect(defaultProjectGlyph(PRESETS)).toBe(PRESETS[0]);
  });
});

describe('glyphOf', () => {
  it('uses a glyph icon and falls back otherwise', () => {
    expect(glyphOf({ kind: 'glyph', bits: '101101111' } as never, TABLE_GLYPH)).toBe('101101111');
    expect(glyphOf({ kind: 'emoji', value: '💰' }, TABLE_GLYPH)).toBe(TABLE_GLYPH);
    expect(glyphOf(null, LOGO)).toBe(LOGO);
    expect(glyphOf({ kind: 'glyph', bits: 'nonsense' } as never, LOGO)).toBe(LOGO);
  });
});

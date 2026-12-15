import type { ItemIcon, ViewType } from '../../../shared/types.ts';

/** 0 dim, 1 lit, 2 lit in the accent. */
export type Cell = 0 | 1 | 2;
/** Nine cells row by row from the top left, as '0' | '1' | '2'. */
export type Bits = string;

export const LOGO: Bits = '111010010';
export const TABLE_GLYPH: Bits = '100110111';
export const VIEW_GLYPHS: Record<ViewType, Bits> = {
  grid: '111111111',
  kanban: '101101101',
  calendar: '000112111',
  gallery: '101000101',
  list: '010010010',
  form: '111000011',
};

export const PRESETS: readonly Bits[] = [
  '111110100', '101101111', '110110110', '010111010', '100010001', '111101111',
  '001011111', '111000111', '101010101', '110011001', '011110100', '111100100',
  '100100111', '010010010', '111111000', '001010100', '110111011', '101111101',
];

export function normalizeBits(input: string): Bits | null {
  const s = input.replace(/[\s/]/g, '');
  return /^[012]{9}$/.test(s) && /[12]/.test(s) ? s : null;
}

export function cells(bits: Bits): Cell[] {
  return [...bits].map((c) => Number(c) as Cell);
}

export function cycleCell(bits: Bits, index: number): Bits {
  const cs = cells(bits);
  cs[index] = ((cs[index] + 1) % 3) as Cell;
  return normalizeBits(cs.join('')) ?? bits;
}

export function defaultProjectGlyph(used: readonly Bits[]): Bits {
  const taken = new Set(used);
  return PRESETS.find((p) => !taken.has(p)) ?? PRESETS[0];
}

export function glyphOf(icon: ItemIcon | null | undefined, fallback: Bits): Bits {
  return (icon?.kind === 'glyph' && normalizeBits(icon.bits)) || fallback;
}

import type { Choice, TagColor } from '../../shared/types.ts';
import type { Placement } from '../stores/writes.ts';

/** Where a pointer at `pos` drops among items with these middles (in order): before the first one past it. */
export function indexAt(centers: readonly number[], pos: number): number {
  const i = centers.findIndex((c) => pos < c);
  return i < 0 ? centers.length : i;
}

/** The move request for a drop at `index` among a column's cards (without the moving one). */
export function placementAt(ids: readonly string[], index: number): Placement {
  if (index > 0) return { after: ids[index - 1] };
  if (ids.length > 0) return { before: ids[0] };
  return {};
}

export interface Spot {
  col: number;
  index: number;
}

/**
 * Where an arrow key takes a held card. `sizes` counts each column's cards
 * without the held one. Null when the key doesn't move it.
 */
export function keyTarget(sizes: readonly number[], at: Spot, key: string): Spot | null {
  const { col, index } = at;
  switch (key) {
    case 'ArrowUp':
      return index > 0 ? { col, index: index - 1 } : null;
    case 'ArrowDown':
      return index < sizes[col] ? { col, index: index + 1 } : null;
    case 'ArrowLeft':
      return col > 0 ? { col: col - 1, index: Math.min(index, sizes[col - 1]) } : null;
    case 'ArrowRight':
      return col < sizes.length - 1 ? { col: col + 1, index: Math.min(index, sizes[col + 1]) } : null;
    default:
      return null;
  }
}

/** The choices with `id` moved before `beforeId`, or last when it's null. */
export function moveChoice(choices: Choice[], id: string, beforeId: string | null): Choice[] {
  const moving = choices.find((c) => c.id === id);
  if (!moving) return choices;
  const rest = choices.filter((c) => c.id !== id);
  const at = beforeId === null ? rest.length : rest.findIndex((c) => c.id === beforeId);
  if (at < 0) return choices;
  return [...rest.slice(0, at), moving, ...rest.slice(at)];
}

const PALETTE: TagColor[] = ['blue', 'green', 'orange', 'purple', 'red', 'yellow'];

/** A new column's color: the first one no choice uses, else the next in turn. */
export function nextColor(choices: readonly Choice[]): TagColor {
  const used = new Set(choices.map((c) => c.color));
  return PALETTE.find((c) => !used.has(c)) ?? PALETTE[choices.length % PALETTE.length];
}

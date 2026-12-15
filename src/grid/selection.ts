import { MAX_RANGE_ROWS } from './range.ts';

/** The most records one selection holds: the limit for one bulk edit or delete. */
export const MAX_SELECTED = MAX_RANGE_ROWS;

/**
 * `selected` with `ids` ticked (`on`) or unticked. Ticking stops at `max`;
 * `capped` says some were left out.
 */
export function tick(selected: ReadonlySet<string>, ids: string[], on: boolean, max = MAX_SELECTED): { next: Set<string>; capped: boolean } {
  const next = new Set(selected);
  let capped = false;
  for (const id of ids) {
    if (!on) next.delete(id);
    else if (next.has(id)) continue;
    else if (next.size < max) next.add(id);
    else capped = true;
  }
  return { next, capped };
}

/** The header checkbox: whether every record in the view is ticked, some, or none. */
export function tickedState(count: number, total: number | null): 'all' | 'some' | 'none' {
  if (count === 0) return 'none';
  return total !== null && count >= total ? 'all' : 'some';
}

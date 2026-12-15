import type { MoveRequest, ViewConfig } from '../../shared/types.ts';

/** Fields, views and grid rows: what drags and Alt+arrow keys send to the `…/move` endpoints (#27). */

/** An item the pointer can drop next to, with its start and end along the drag's axis. */
export interface Span {
  id: string;
  start: number;
  end: number;
}

export interface Drop {
  body: MoveRequest;
  /** The item that shows the drop marker, and on which side. */
  marker: { id: string; side: 'before' | 'after' };
}

/**
 * Where a pointer at `pos` drops among `spans` (in order, without the item being
 * moved): before the first one whose middle is past it, else after the last.
 * Only on-screen items need be listed, so it works on virtualized lists.
 */
export function dropAt(spans: readonly Span[], pos: number): Drop | null {
  if (spans.length === 0) return null;
  const i = spans.findIndex((s) => pos < (s.start + s.end) / 2);
  if (i >= 0) return { body: { before: spans[i].id }, marker: { id: spans[i].id, side: 'before' } };
  const last = spans[spans.length - 1].id;
  return { body: { after: last }, marker: { id: last, side: 'after' } };
}

/** The move leaves the item where it is: next to the neighbor it already has. */
export function isNoop(body: MoveRequest, prev: string | undefined, next: string | undefined): boolean {
  return (body.before !== undefined && body.before === next) || (body.after !== undefined && body.after === prev);
}

/** `ids` with `id` moved where `body` says: next to its anchor, or last. An unknown anchor changes nothing. */
export function applyMove(ids: readonly string[], id: string, body: MoveRequest): string[] {
  if (!ids.includes(id)) return [...ids];
  const rest = ids.filter((x) => x !== id);
  const anchor = body.before ?? body.after;
  if (anchor === undefined) return [...rest, id];
  const at = rest.indexOf(anchor);
  if (at < 0) return [...ids];
  const i = body.before !== undefined ? at : at + 1;
  return [...rest.slice(0, i), id, ...rest.slice(i)];
}

/** The request that moves `id` one place back (-1) or forward (+1) among `ids`; null at either end. */
export function step(ids: readonly string[], id: string, delta: -1 | 1): MoveRequest | null {
  const at = ids.indexOf(id);
  const to = at + delta;
  if (at < 0 || to < 0 || to >= ids.length) return null;
  return delta < 0 ? { before: ids[to] } : { after: ids[to] };
}

/**
 * Where a moved record lands in its list, counted without it, as moveRecord
 * takes it: `from` is its offset now, `anchor` the anchor's offset (both with it).
 */
export function landing(from: number, anchor: number, side: 'before' | 'after'): number {
  const without = anchor > from ? anchor - 1 : anchor;
  return side === 'before' ? without : without + 1;
}

/**
 * Grid rows drag only in the table's own order. A sort or a grouping
 * decides where rows sit, so a dropped row would jump straight back.
 */
export function rowsMovable(config: Pick<ViewConfig, 'sort' | 'group'>, grouped: boolean): boolean {
  return config.sort.length === 0 && !grouped;
}

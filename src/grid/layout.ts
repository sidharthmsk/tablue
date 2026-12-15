import type { RowHeight } from '../../shared/types.ts';

export const HEADER_HEIGHT = 27;
export const GROUP_HEIGHT = 32;
export const FOOTER_HEIGHT = 28;
export const ROW_HEIGHT: Record<RowHeight, number> = { short: 30, medium: 38, tall: 55 };

/** File-text snippets need two lines; ordinary search keeps the saved density. */
export function gridDensity(saved: RowHeight, searching: boolean, hasSnippets: boolean): RowHeight {
  return searching && hasSnippets ? 'tall' : saved;
}

export interface GridMetrics {
  header: number;
  group: number;
  footer: number;
  rows: Record<RowHeight, number>;
}

/**
 * How much of the text scale rows take: rows grow with the text size, but at
 * about half the rate, so 19 px text doesn't turn a dense table into a list.
 * Kept in step with --tb-row-scale in base.css.
 */
export function rowScale(scale: number): number {
  return Math.min(1.14, Math.max(1, 1 + (scale - 1) * 0.45));
}

/** The grid's heights at a text scale (prefs.ts `currentScale()`), in whole pixels. */
export function gridMetrics(scale: number): GridMetrics {
  const s = (px: number) => Math.round(px * rowScale(scale));
  return {
    header: s(HEADER_HEIGHT),
    group: s(GROUP_HEIGHT),
    footer: s(FOOTER_HEIGHT),
    rows: { short: s(ROW_HEIGHT.short), medium: s(ROW_HEIGHT.medium), tall: s(ROW_HEIGHT.tall) },
  };
}

export interface GroupSize {
  count: number;
  collapsed: boolean;
}

export type Item =
  | { kind: 'group'; group: number; v: number; top: number }
  | { kind: 'row'; v: number; offset: number; index: number; group: number; top: number };

export interface Layout {
  /** Body height in pixels, below the column header. */
  height: number;
  /** Rows on screen, skipping collapsed groups. */
  rows: number;
  /** Group header rows. */
  headers: number;
  /** Headers and rows overlapping [top, bottom), in body pixels. */
  itemsIn(top: number, bottom: number): Item[];
  /** Where visual row `v` is: its record offset, index in its group, group and top. */
  row(v: number): { offset: number; index: number; group: number; top: number };
  /** The visual row showing record `offset`, or null when its group is collapsed or it's past the end. */
  visual(offset: number): number | null;
}

/** The last index whose value is at most `x`; `values` is ascending. */
function lastAtMost(values: number[], x: number): number {
  let lo = 0;
  let hi = values.length - 1;
  let found = 0;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (values[mid] <= x) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

/**
 * Lays out groups of rows, each under an optional header. Arithmetic only,
 * so a million rows in a thousand groups costs nothing to place.
 */
export function computeLayout(sizes: GroupSize[], rowHeight: number, headers: boolean, groupHeight = GROUP_HEIGHT): Layout {
  const head = headers ? groupHeight : 0;
  const tops: number[] = [];
  const offsets: number[] = [];
  const firstV: number[] = [];
  let y = 0;
  let offset = 0;
  let v = 0;
  for (const s of sizes) {
    tops.push(y);
    offsets.push(offset);
    firstV.push(v);
    const shown = s.collapsed ? 0 : s.count;
    y += head + shown * rowHeight;
    offset += s.count;
    v += shown;
  }

  return {
    height: y,
    rows: v,
    headers: headers ? sizes.length : 0,
    itemsIn(from, to) {
      const out: Item[] = [];
      if (sizes.length === 0) return out;
      for (let g = lastAtMost(tops, Math.max(0, from)); g < sizes.length && tops[g] < to; g++) {
        if (headers && tops[g] + head > from) out.push({ kind: 'group', group: g, v: firstV[g], top: tops[g] });
        if (sizes[g].collapsed) continue;
        const rowsTop = tops[g] + head;
        const first = Math.max(0, Math.floor((from - rowsTop) / rowHeight));
        const last = Math.min(sizes[g].count - 1, Math.ceil((to - rowsTop) / rowHeight) - 1);
        for (let i = first; i <= last; i++) {
          out.push({ kind: 'row', v: firstV[g] + i, offset: offsets[g] + i, index: i, group: g, top: rowsTop + i * rowHeight });
        }
      }
      return out;
    },
    row(visual) {
      // Groups showing no rows share firstV with the next one, so the last
      // match is the group that holds the row.
      const g = lastAtMost(firstV, visual);
      const index = visual - firstV[g];
      return { offset: offsets[g] + index, index, group: g, top: tops[g] + head + index * rowHeight };
    },
    visual(offset) {
      if (sizes.length === 0) return null;
      // Empty groups share their offset with the next one, so the last match holds the row.
      const g = lastAtMost(offsets, offset);
      if (offset < offsets[g] || offset >= offsets[g] + sizes[g].count || sizes[g].collapsed) return null;
      return firstV[g] + offset - offsets[g];
    },
  };
}

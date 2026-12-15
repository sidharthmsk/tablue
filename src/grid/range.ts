/** A cell by visual row and column index (0 is the primary field). */
export interface Cell {
  v: number;
  col: number;
}

/** A selection: where it started and where it ends now. */
export interface Range {
  anchor: Cell;
  focus: Cell;
}

/** Inclusive bounds. */
export interface Rect {
  top: number;
  bottom: number;
  left: number;
  right: number;
}

export type Move = 'down' | 'right' | 'left';

export const single = (cell: Cell): Range => ({ anchor: cell, focus: cell });

export const sameCell = (a: Cell, b: Cell) => a.v === b.v && a.col === b.col;

export function rectOf({ anchor, focus }: Range): Rect {
  return {
    top: Math.min(anchor.v, focus.v),
    bottom: Math.max(anchor.v, focus.v),
    left: Math.min(anchor.col, focus.col),
    right: Math.max(anchor.col, focus.col),
  };
}

export function contains(r: Rect, c: Cell): boolean {
  return c.v >= r.top && c.v <= r.bottom && c.col >= r.left && c.col <= r.right;
}

export function isSingle(r: Range): boolean {
  return sameCell(r.anchor, r.focus);
}

/** `r` inside a grid of `rows` × `cols`; the same object when it already fits, null when the grid is empty. */
export function clampRange(r: Range, rows: number, cols: number): Range | null {
  if (rows === 0 || cols === 0) return null;
  const clamp = (c: Cell): Cell => ({ v: Math.min(c.v, rows - 1), col: Math.min(c.col, cols - 1) });
  const anchor = clamp(r.anchor);
  const focus = clamp(r.focus);
  return sameCell(anchor, r.anchor) && sameCell(focus, r.focus) ? r : { anchor, focus };
}

/** The cell after committing an edit. Right and left wrap to the next or previous row. */
export function step(c: Cell, move: Move, rows: number, cols: number): Cell {
  switch (move) {
    case 'down':
      return { ...c, v: Math.max(0, Math.min(rows - 1, c.v + 1)) };
    case 'right':
      return c.col < cols - 1 ? { ...c, col: c.col + 1 } : c.v < rows - 1 ? { v: c.v + 1, col: 0 } : c;
    case 'left':
      return c.col > 0 ? { ...c, col: c.col - 1 } : c.v > 0 ? { v: c.v - 1, col: cols - 1 } : c;
  }
}

/** The most rows a paste, copy or clear touches. */
export const MAX_RANGE_ROWS = 1000;

export interface PastePlan {
  /** The top-left target cell. */
  top: number;
  left: number;
  /** Text per target cell; null leaves the cell unchanged. Row i goes to visual row top + i. */
  rows: (string | null)[][];
  /** How many of the last `rows` are past the end and become new records. */
  newRows: number;
  /** Some of the clipboard didn't fit and was left out. */
  clipped: boolean;
}

/**
 * Where a paste lands: from the selection's top-left cell, or filling the
 * selection when the clipboard holds one value. At most `maxRows` rows.
 */
export function planPaste(target: Rect, clip: string[][], rowCount: number, colCount: number, canAddRows: boolean, maxRows = MAX_RANGE_ROWS): PastePlan {
  const fill = clip.length === 1 && clip[0].length === 1;
  let height = fill ? target.bottom - target.top + 1 : clip.length;
  let width = fill ? target.right - target.left + 1 : Math.max(0, ...clip.map((r) => r.length));
  let clipped = false;
  if (width > colCount - target.left) {
    width = Math.max(0, colCount - target.left);
    clipped = true;
  }
  const room = Math.min(maxRows, canAddRows ? Infinity : rowCount - target.top);
  if (height > room) {
    height = Math.max(0, room);
    clipped = true;
  }
  const rows = Array.from({ length: height }, (_, i) =>
    Array.from({ length: width }, (_, j) => (fill ? clip[0][0] : (clip[i][j] ?? null))),
  );
  return { top: target.top, left: target.left, rows, newRows: Math.max(0, target.top + height - rowCount), clipped };
}

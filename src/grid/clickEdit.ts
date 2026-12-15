import type { FieldType } from '../../shared/types.ts';
import type { Cell } from './range.ts';

/** What a press-and-release on a grid cell does once it's selected (#64). */
export type ClickAction = 'edit' | 'toggle' | 'none';

export interface CellClick {
  /** The cell under the press, or null when it started off a cell. */
  down: Cell | null;
  /** The cell under the release. */
  up: Cell | null;
  /** The cell being edited, if any. */
  editing: Cell | null;
  type: FieldType | undefined;
  pointerType: string;
  /** The press was on a cell that was already the single selected cell. */
  wasFocus: boolean;
  shift: boolean;
  /** Cmd or Ctrl was held. */
  mod: boolean;
  /** The click count: 2 and up are the later clicks of a double-click. */
  detail: number;
  /** The release was on a link or button inside the cell, such as a URL or email. */
  onControl: boolean;
}

const same = (a: Cell, b: Cell) => a.v === b.v && a.col === b.col;

/**
 * A single mouse or pen click on a cell edits it: the press selects (so drags
 * and shift-clicks still make ranges) and the release opens the editor. A
 * checkbox toggles instead. Touch keeps tap-to-select, tap-again-to-edit, so a
 * finger can move around the grid without the keyboard popping up each time.
 * Read-only cells say 'edit' too; the grid's editor refuses them and they stay selected.
 */
export function clickAction(c: CellClick): ClickAction {
  if (!c.up || !c.down || !same(c.down, c.up)) return 'none'; // a drag, or a release off the cell
  if (c.editing && same(c.editing, c.up)) return 'none'; // don't reset an open editor
  if (c.shift || c.mod || c.onControl) return 'none';
  if (c.pointerType === 'touch') {
    if (!c.wasFocus) return 'none';
    return c.type === 'checkbox' ? 'toggle' : 'edit';
  }
  if (c.detail > 1) return 'none';
  return c.type === 'checkbox' ? 'toggle' : 'edit';
}

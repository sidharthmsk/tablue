import type { CellValue, RecordUpdate } from '../../shared/types.ts';

export type Values = Record<string, CellValue>;

/** One record's change: the changed fields' values before and after. */
export interface Change {
  id: string;
  before: Values;
  after: Values;
}

export type Step =
  | { kind: 'update'; changes: Change[] }
  | { kind: 'create'; records: { id: string; fields: Values }[] };

/** What one ⌘Z undoes: a user action, such as a paste that both edits and creates records. */
export interface Entry {
  label: string;
  steps: Step[];
}

export type Direction = 'undo' | 'redo';

export const MAX_ENTRIES = 100;

export const same = (a: CellValue | undefined, b: CellValue | undefined) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

export function entry(label: string): Entry {
  return { label, steps: [] };
}

/** One table's undo and redo stacks, for this tab's own writes. */
export class History {
  readonly undo: Entry[] = [];
  readonly redo: Entry[] = [];

  /** Adds `step` to `entry`, which goes on the undo stack with its first step. Any new action clears redo. */
  add(e: Entry, step: Step) {
    e.steps.push(step);
    if (e.steps.length === 1) {
      this.undo.push(e);
      if (this.undo.length > MAX_ENTRIES) this.undo.shift();
    }
    this.redo.length = 0;
  }

  /** Points every step at record `to` instead of `from`: a redone new record comes back with a new ID. */
  rename(from: string, to: string) {
    for (const e of [...this.undo, ...this.redo]) {
      for (const step of e.steps) {
        const items = step.kind === 'update' ? step.changes : step.records;
        for (const item of items) if (item.id === from) item.id = to;
      }
    }
  }
}

const histories = new Map<string, History>();

export function historyFor(tableId: string): History {
  let h = histories.get(tableId);
  if (!h) histories.set(tableId, (h = new History()));
  return h;
}

/**
 * The writes that take `changes` back (undo) or forward again (redo). A field
 * whose current value isn't the one this tab left there was changed since, by
 * someone else or another action, and is skipped rather than overwritten.
 * A record or field that isn't loaded can't be checked, so it's written anyway.
 */
export function revert(changes: Change[], dir: Direction, current: (id: string) => Values | undefined): { updates: RecordUpdate[]; skipped: number } {
  const updates: RecordUpdate[] = [];
  let skipped = 0;
  for (const c of changes) {
    const [expected, target] = dir === 'undo' ? [c.after, c.before] : [c.before, c.after];
    const now = current(c.id);
    const fields: Values = {};
    for (const [f, value] of Object.entries(target)) {
      if (now && f in now && !same(now[f], expected[f])) skipped++;
      else fields[f] = value;
    }
    if (Object.keys(fields).length > 0) updates.push({ id: c.id, fields });
  }
  return { updates, skipped };
}

import { historyFor, revert, type Direction } from './history.ts';
import { recordCache } from './records.ts';
import { showToast } from './toasts.ts';
import { createRecords, deleteRecords, updateRecords } from './writes.ts';

let busy = false;

/**
 * Takes the table's last action back (undo) or forward again (redo). Values
 * changed since are left alone. If a write is refused, its toast says why and
 * the entry leaves the history, which no longer matches the records.
 */
export async function step(tableId: string, dir: Direction) {
  if (busy) return;
  const history = historyFor(tableId);
  const [from, to] = dir === 'undo' ? [history.undo, history.redo] : [history.redo, history.undo];
  const e = from.pop();
  if (!e) return showToast(dir === 'undo' ? 'Nothing to undo' : 'Nothing to redo');
  // On the other stack first, so a redone record's new ID reaches this entry too.
  to.push(e);
  busy = true;
  const cache = recordCache(tableId);
  let ok = true;
  let skipped = 0;
  try {
    for (const s of dir === 'undo' ? [...e.steps].reverse() : e.steps) {
      if (s.kind === 'update') {
        const { updates, skipped: n } = revert(s.changes, dir, (id) => cache.get(id)?.fields);
        skipped += n;
        if (updates.length > 0) ok = (await updateRecords(tableId, updates, { undo: null })) && ok;
      } else if (dir === 'undo') {
        ok = (await deleteRecords(tableId, s.records.map((r) => r.id))) && ok;
      } else {
        const created = await createRecords(tableId, s.records.map((r) => ({ fields: r.fields })), {}, undefined, { undo: null });
        created?.forEach((r, i) => history.rename(s.records[i].id, r.id));
        ok = created?.length === s.records.length && ok;
      }
    }
  } finally {
    busy = false;
  }
  if (!ok) {
    to.splice(to.indexOf(e), 1);
    return;
  }
  const done = `${dir === 'undo' ? 'Undid' : 'Redid'} ${e.label}`;
  showToast(skipped > 0 ? `${done}. Some values changed since and weren't ${dir === 'undo' ? 'undone' : 'redone'}.` : done);
}

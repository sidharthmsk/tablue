import type { Workspace } from '../../shared/types.ts';

const KEY = 'tabula.recent';
export const RECENT_MAX = 20;

export type RecentKind = 'table' | 'view' | 'app';

/** A table, view or app opened in this browser. */
export interface Recent {
  kind: RecentKind;
  id: string;
}

function isKind(value: unknown): value is RecentKind {
  return value === 'table' || value === 'view' || value === 'app';
}

/**
 * Recents from stored JSON: the current `{ kind, id }` entries, or the old
 * plain table-id strings. Unknown and duplicate entries are dropped, keeping
 * the first (newest) of each.
 */
export function parseRecents(value: unknown): Recent[] {
  if (!Array.isArray(value)) return [];
  const seen = new Set<string>();
  const out: Recent[] = [];
  for (const entry of value) {
    const recent: Recent | null = typeof entry === 'string'
      ? { kind: 'table', id: entry }
      : entry && typeof entry === 'object' && typeof (entry as Recent).id === 'string' && isKind((entry as Recent).kind)
        ? { kind: (entry as Recent).kind, id: (entry as Recent).id }
        : null;
    if (!recent) continue;
    const key = `${recent.kind}:${recent.id}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(recent);
  }
  return out;
}

/** `entry` first, the same item removed from deeper in the list, and the list kept to `max`. */
export function addRecent(list: readonly Recent[], entry: Recent, max = RECENT_MAX): Recent[] {
  return [entry, ...list.filter((x) => !(x.kind === entry.kind && x.id === entry.id))].slice(0, max);
}

/** The items opened in this browser, most recent first. */
export function recentItems(): Recent[] {
  try {
    return parseRecents(JSON.parse(localStorage.getItem(KEY) ?? '[]'));
  } catch {
    return [];
  }
}

export function rememberRecent(kind: RecentKind, id: string) {
  const next = addRecent(recentItems(), { kind, id });
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
  } catch {
    // Private mode: recents just aren't remembered.
  }
}

/** Table IDs opened in this browser, most recent first. A view's own entry isn't a table. */
export function recentTableIds(): string[] {
  return recentItems().filter((r) => r.kind === 'table').map((r) => r.id);
}

/** Table IDs behind the recents, views resolved through the workspace: for Home and record search. */
export function recentTableOrder(ws: Workspace): string[] {
  const ids = recentItems().flatMap((r) => {
    if (r.kind === 'table') return [r.id];
    if (r.kind === 'view') {
      const tableId = ws.views.find((v) => v.id === r.id)?.tableId;
      return tableId ? [tableId] : [];
    }
    return [];
  });
  return [...new Set(ids)];
}

import type { SearchResponse, Workspace } from '../../shared/types.ts';
import { api } from '../api.ts';

export interface NameMatch {
  kind: 'table' | 'view';
  id: string;
  tableId: string;
  name: string;
  /** The project, for tables; the table, for views. */
  context: string;
  viewType?: Workspace['views'][number]['type'];
}

/** Tables and views whose names contain `q`, names that start with it first. */
export function matchNames(ws: Workspace, q: string, limit = 8): NameMatch[] {
  const needle = q.trim().toLowerCase();
  if (!needle) return [];
  const tableName = new Map(ws.tables.map((t) => [t.id, t.name]));
  const projectName = new Map(ws.projects.map((p) => [p.id, p.name]));
  const all: NameMatch[] = [
    ...ws.tables.map((t) => ({ kind: 'table' as const, id: t.id, tableId: t.id, name: t.name, context: projectName.get(t.projectId) ?? '' })),
    ...ws.views.map((v) => ({ kind: 'view' as const, id: v.id, tableId: v.tableId, name: v.name, context: tableName.get(v.tableId) ?? '', viewType: v.type })),
  ];
  return all
    .map((m) => ({ m, at: m.name.toLowerCase().indexOf(needle) }))
    .filter((x) => x.at >= 0)
    .sort((a, b) => Number(a.at !== 0) - Number(b.at !== 0) || Number(a.m.kind === 'view') - Number(b.m.kind === 'view') || a.m.name.localeCompare(b.m.name))
    .slice(0, limit)
    .map((x) => x.m);
}

/** Recent results by query. Any live change clears it, so results never go stale. */
const cache = new Map<string, SearchResponse>();
const MAX_CACHED = 50;

export function forgetSearches() {
  cache.clear();
}

/** Records, fields and choices matching `q`, from the server's index. */
export async function searchRecords(q: string, signal: AbortSignal): Promise<SearchResponse> {
  const key = q.trim().toLowerCase();
  const hit = cache.get(key);
  if (hit) return hit;
  const res = await api<SearchResponse>('POST', '/search', { q: key }, signal);
  if (cache.size >= MAX_CACHED) cache.delete(cache.keys().next().value!);
  cache.set(key, res);
  return res;
}

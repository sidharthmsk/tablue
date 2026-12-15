import type { Workspace } from '../../../shared/types.ts';

/** A project's folded count, worded as Home words it: "3 tables · 1 app", "1 app". */
export function projectCount(ws: Workspace, projectId: string): string {
  const tables = ws.tables.filter((t) => t.projectId === projectId).length;
  const apps = ws.apps.filter((a) => a.projectId === projectId).length;
  const parts = [`${tables} ${tables === 1 ? 'table' : 'tables'}`];
  if (apps > 0) parts.push(`${apps} ${apps === 1 ? 'app' : 'apps'}`);
  return parts.join(' · ');
}

/** Just the tables, as the flyout head says it: "3 tables", "1 table". */
export function tableCount(ws: Workspace, projectId: string): string {
  const tables = ws.tables.filter((t) => t.projectId === projectId).length;
  return `${tables} ${tables === 1 ? 'table' : 'tables'}`;
}

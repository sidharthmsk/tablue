import type { AppSummary, Project, Table, ViewSummary, Workspace } from '../../shared/types.ts';

/** A starred table, view or app, with what's needed to show and open it. */
export type Favorite = (
  | { kind: 'table'; table: Table }
  | { kind: 'view'; view: ViewSummary; table: Table }
  | { kind: 'app'; app: AppSummary }
) & { id: string; name: string; href: string; project: Project | undefined };

/**
 * The workspace's favorites in the order they were starred. IDs that no
 * longer match a table, view or app (deleted since) are dropped.
 */
export function resolveFavorites(ws: Workspace | null): Favorite[] {
  if (!ws) return [];
  const tables = new Map(ws.tables.map((t) => [t.id, t]));
  const apps = new Map(ws.apps.map((a) => [a.id, a]));
  const views = new Map(ws.views.map((v) => [v.id, v]));
  const projects = new Map(ws.projects.map((p) => [p.id, p]));
  return ws.favorites.flatMap((id): Favorite[] => {
    const table = tables.get(id);
    if (table) return [{ kind: 'table', table, id, name: table.name, href: `/t/${id}`, project: projects.get(table.projectId) }];
    const app = apps.get(id);
    if (app) return [{ kind: 'app', app, id, name: app.name, href: `/a/${id}`, project: app.projectId ? projects.get(app.projectId) : undefined }];
    const view = views.get(id);
    const viewTable = view && tables.get(view.tableId);
    if (view && viewTable) {
      return [{ kind: 'view', view, table: viewTable, id, name: view.name, href: `/t/${viewTable.id}/${id}`, project: projects.get(viewTable.projectId) }];
    }
    return [];
  });
}

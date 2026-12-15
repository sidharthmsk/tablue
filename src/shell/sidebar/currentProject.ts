import type { Workspace } from '../../../shared/types.ts';
import type { Route } from '../../router.ts';

/**
 * The project the sidebar panel shows: the one holding what is open, else the last one
 * opened, else the first. A table or app the workspace does not list yet (just created)
 * keeps the last project rather than jumping.
 */
export function currentProject(route: Route, ws: Workspace, lastProject: string | null): string | null {
  const has = (id: string | null | undefined) => (id && ws.projects.some((p) => p.id === id) ? id : null);
  const fromRoute =
    route.name === 'table' ? ws.tables.find((t) => t.id === route.tableId)?.projectId
    : route.name === 'app' ? ws.apps.find((a) => a.id === route.appId)?.projectId
    : route.name === 'diagram' ? route.projectId
    : null;
  return has(fromRoute) ?? has(lastProject) ?? ws.projects[0]?.id ?? null;
}

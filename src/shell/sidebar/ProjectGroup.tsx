import { useState } from 'react';
import type { AppSummary, Project, Table, ViewSummary, Workspace } from '../../../shared/types.ts';
import type { Route } from '../../router.ts';
import { Glyph } from '../../ui/glyph/Glyph.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { Highlight } from './Highlight.tsx';
import { ProjectItems } from './ProjectItems.tsx';
import { ProjectMenu } from './ProjectMenu.tsx';
import { projectGlyph } from './projectGlyph.ts';

/**
 * One project in the sidebar tree: a header that only folds or unfolds it, then
 * its apps, tables (and their views) and + New. Never navigates.
 */
export function ProjectGroup({ ws, project, route, open, onToggle, expanded, onToggleTable, query, filtering, entries }: {
  ws: Workspace;
  project: Project;
  route: Route;
  open: boolean;
  onToggle: () => void;
  expanded: ReadonlySet<string>;
  onToggleTable: (tableId: string) => void;
  query?: string;
  /** The filter narrows the rows; the project stays open and its fold state is untouched. */
  filtering?: boolean;
  /** The rows to show while filtering; otherwise the whole project is listed. */
  entries?: { apps: AppSummary[]; tables: { table: Table; views: ViewSummary[] }[] };
}) {
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const id = `tb-project-items-${project.id}`;
  const apps = entries ? entries.apps : ws.apps.filter((a) => a.projectId === project.id);
  const tables = entries ? entries.tables : ws.tables.filter((t) => t.projectId === project.id).map((table) => ({ table, views: [] }));

  const head = (
    <>
      <span className="tb-project__chevron" aria-hidden="true" style={{ transform: open ? undefined : 'rotate(-90deg)' }}>
        <Icon name="chevron" size="xs" />
      </span>
      <Glyph bits={projectGlyph(project, ws)} size={20} tile />
      <span className="tb-project__name">{query ? <Highlight text={project.name} query={query} /> : project.name}</span>
    </>
  );

  return (
    <div className="tb-project">
      <div className="tb-project__row" onContextMenu={filtering ? undefined : (e) => { e.preventDefault(); setMenu(e.currentTarget); }}>
        {filtering ? (
          <div className="tb-project__head tb-project__head--static">{head}</div>
        ) : (
          <button type="button" className="tb-project__head" aria-expanded={open} aria-controls={id} onClick={onToggle}>
            {head}
          </button>
        )}
        {!filtering && (
          <span className="tb-project__actions">
            <button type="button" className="tb-icon-btn" aria-label={`More for ${project.name}`} aria-haspopup="menu" onClick={(e) => setMenu(e.currentTarget)}>
              <Icon name="more" size="sm" />
            </button>
          </span>
        )}
      </div>
      {open && (
        <div className="tb-project__items" id={id}>
          <ProjectItems
            ws={ws}
            project={project}
            route={route}
            apps={apps}
            tables={tables}
            expanded={expanded}
            onToggleTable={onToggleTable}
            query={query}
            filtering={filtering}
          />
        </div>
      )}
      {menu && <ProjectMenu ws={ws} project={project} anchor={menu} route={route} onClose={() => setMenu(null)} />}
    </div>
  );
}

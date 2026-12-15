import { useState } from 'react';
import type { AppSummary, Project, Table, ViewSummary, Workspace } from '../../../shared/types.ts';
import { AppDialog } from '../../apps/AppDialog.tsx';
import { TemplateDialog } from '../../apps/TemplateDialog.tsx';
import type { Route } from '../../router.ts';
import { Glyph } from '../../ui/glyph/Glyph.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { Link } from '../../ui/Link.tsx';
import { Menu } from '../../ui/Menu.tsx';
import { viewGlyph } from '../../ui/viewGlyph.ts';
import { Highlight } from './Highlight.tsx';
import { ItemRow } from './ItemRow.tsx';
import { NewTableDialog } from './ProjectMenu.tsx';

/** A table and the views to show under it: all of them when open, else only the filter's matches. */
export interface TableEntry {
  table: Table;
  views: ViewSummary[];
}

/**
 * The rows inside a project: apps first, then tables (a table with two or more
 * views folds them out), then + New. Shared by the sidebar tree and the rail's
 * project flyout so the two can't drift apart.
 */
export function ProjectItems({ ws, project, route, apps, tables, expanded, onToggleTable, query, filtering }: {
  ws: Workspace;
  project: Project;
  route: Route;
  apps: AppSummary[];
  tables: TableEntry[];
  expanded: ReadonlySet<string>;
  onToggleTable: (tableId: string) => void;
  /** The sidebar filter's text, marked in each name. */
  query?: string;
  /** While filtering, the tree's open state is fixed and + New is hidden. */
  filtering?: boolean;
}) {
  const [addAnchor, setAddAnchor] = useState<HTMLElement | null>(null);
  const [dialog, setDialog] = useState<'newTable' | 'newApp' | 'template' | null>(null);
  const tableCount = ws.tables.filter((t) => t.projectId === project.id).length;
  const appId = route.name === 'app' ? route.appId : null;
  const tableId = route.name === 'table' ? route.tableId : null;

  return (
    <>
      {apps.map((a) => (
        <ItemRow key={a.id} item={{ kind: 'app', id: a.id, name: a.name, icon: a.icon }} favorite={ws.favorites.includes(a.id)} active={a.id === appId} query={query} />
      ))}
      {tables.map(({ table, views: matched }) => {
        const allViews = ws.views.filter((v) => v.tableId === table.id);
        // Every table with a view gets a chevron, so single-view tables keep the same tree grammar.
        const many = allViews.length > 0;
        const showViews = matched.length > 0 || (many && !filtering && expanded.has(table.id));
        const views = matched.length > 0 ? matched : showViews ? allViews : [];
        const isOpenTable = table.id === tableId;
        const activeView = isOpenTable ? (route.name === 'table' ? route.viewId : null) ?? allViews[0]?.id : null;
        const tableActive = isOpenTable && !showViews;
        return (
          <div key={table.id} className="tb-panel__table">
            <ItemRow
              item={{ kind: 'table', id: table.id, name: table.name, icon: table.icon }}
              favorite={ws.favorites.includes(table.id)}
              active={tableActive}
              parent={isOpenTable && showViews}
              query={query}
              lead={!many ? <span className="tb-panel__twist tb-panel__twist--leaf" aria-hidden="true" /> : (
                <button
                  type="button"
                  className="tb-panel__twist"
                  aria-label={showViews ? `Collapse ${table.name}` : `Expand ${table.name}`}
                  aria-expanded={showViews}
                  disabled={filtering}
                  onClick={() => onToggleTable(table.id)}
                >
                  <span style={{ transform: showViews ? undefined : 'rotate(-90deg)', display: 'flex' }}><Icon name="chevron" size="sm" /></span>
                </button>
              )}
            />
            {showViews && views.map((v) => (
              <Link
                key={v.id}
                href={`/t/${table.id}/${v.id}`}
                className="tb-nav-item tb-panel__view"
                aria-current={v.id === activeView ? 'page' : undefined}
                data-nav-row=""
                data-filter-target=""
              >
                <span className="tb-nav-item__icon"><Glyph bits={viewGlyph(v)} size={16} neutral={v.id !== activeView} /></span>
                <span className="tb-nav-item__label">{query ? <Highlight text={v.name} query={query} /> : v.name}</span>
              </Link>
            ))}
          </div>
        );
      })}
      {!filtering && (
        <>
          {/* One add control for both kinds: keep the panel short, and say what can be made when it opens. */}
          <button
            type="button"
            className="tb-nav-item tb-nav-item--add"
            aria-haspopup="menu"
            aria-expanded={addAnchor !== null}
            onClick={(e) => setAddAnchor(addAnchor ? null : e.currentTarget)}
          >
            <span className="tb-nav-item__icon"><Icon name="plus" size="md" /></span>
            <span className="tb-nav-item__label">New</span>
          </button>
          {addAnchor && (
            <Menu
              anchor={addAnchor}
              label="New in this project"
              onClose={() => setAddAnchor(null)}
              items={[
                { label: 'Table', onSelect: () => setDialog('newTable') },
                { label: 'App', disabled: tableCount === 0, onSelect: () => setDialog('newApp') },
                { label: 'Template…', onSelect: () => setDialog('template') },
              ]}
            />
          )}
        </>
      )}
      {dialog === 'newTable' && <NewTableDialog project={project} onClose={() => setDialog(null)} />}
      {dialog === 'newApp' && <AppDialog mode={{ kind: 'new', projectId: project.id }} onClose={() => setDialog(null)} />}
      {dialog === 'template' && <TemplateDialog projectId={project.id} onClose={() => setDialog(null)} />}
    </>
  );
}

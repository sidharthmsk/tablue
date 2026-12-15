import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { resolveFavorites } from '../stores/favorites.ts';
import type { User, Workspace } from '../../shared/types.ts';
import type { Route } from '../router.ts';
import { useStore } from '../stores/store.ts';
import { createProject, workspace } from '../stores/workspace.ts';
import { NameDialog } from '../ui/Dialog.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { LOGO } from '../ui/glyph/bits.ts';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Link } from '../ui/Link.tsx';
import { MOD } from '../ui/keys.ts';
import { setSidebarCollapsed, sidebarCollapsed } from './sidebar/collapsed.ts';
import { currentProject } from './sidebar/currentProject.ts';
import { FavoriteRow } from './sidebar/FavoriteRow.tsx';
import { filterTree } from './sidebar/filterTree.ts';
import { Highlight } from './sidebar/Highlight.tsx';
import { lastProject, rememberProject } from './sidebar/lastProject.ts';
import { sidebarOpen } from './sidebar/navOpen.ts';
import { ProjectGroup } from './sidebar/ProjectGroup.tsx';
import { projectGlyph } from './sidebar/projectGlyph.ts';
import { Rail } from './sidebar/Rail.tsx';
import { clearSidebarExpandedProjects, setSidebarProjectExpanded, sidebarExpandedProjects } from './sidebar/sidebarExpanded.ts';

/** The current project's title, opening the navigation sheet. Shown only on narrow screens. */
export function SidebarButton() {
  const open = useStore(sidebarOpen);
  const ws = useStore(workspace);
  const id = useStore(lastProject);
  const project = ws?.projects.find((p) => p.id === id) ?? null;
  return (
    <button type="button" className="tb-icon-btn tb-sidebar-btn" aria-label={project ? `${project.name}, open sidebar` : 'Open sidebar'} aria-expanded={open} onClick={() => sidebarOpen.set(true)}>
      {project && ws ? (
        <>
          <Glyph bits={projectGlyph(project, ws)} size={20} tile />
          <span className="tb-sidebar-btn__name">{project.name}</span>
          <Icon name="chevron" size="xs" />
        </>
      ) : (
        <Icon name="menu" />
      )}
    </button>
  );
}

export function Sidebar({ route, workspace: ws, me, onSearch }: { route: Route; workspace: Workspace | null; me: User; onSearch: (query?: string) => void }) {
  const collapsed = useStore(sidebarCollapsed);
  const last = useStore(lastProject);
  const [newProject, setNewProject] = useState(false);
  const current = ws ? currentProject(route, ws, last) : last;
  useEffect(() => {
    if (ws) rememberProject(current);
  }, [ws, current]);

  const cls = ['tb-sidebar', collapsed && 'tb-sidebar--collapsed'].filter(Boolean).join(' ');
  return (
    <nav className={cls} aria-label="Workspace">
      <Rail
        route={route}
        ws={ws}
        current={current}
        me={me}
        onSearch={() => onSearch()}
        onNewProject={() => setNewProject(true)}
      />
      <SidebarPanel route={route} ws={ws} me={me} current={current} onSearch={onSearch} onNewProject={() => setNewProject(true)} />
      {newProject && (
        <NameDialog
          title="New project"
          label="Project name"
          submitLabel="Create project"
          onClose={() => setNewProject(false)}
          onSubmit={async (name) => {
            rememberProject(await createProject(name));
          }}
        />
      )}
    </nav>
  );
}

/**
 * The expanded sidebar: the filter, search, Home, favorites, the tree of every
 * project (apps first, then tables, then + New) and the foot. The rail replaces
 * it when the sidebar is collapsed.
 */
function SidebarPanel({ route, ws, me, current, onSearch, onNewProject }: {
  route: Route;
  ws: Workspace | null;
  me: User;
  current: string | null;
  onSearch: (query?: string) => void;
  onNewProject: () => void;
}) {
  const [filter, setFilter] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const known = ws?.projects.map((p) => p.id) ?? [];
  const knownKey = known.join(',');
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => sidebarExpandedProjects(me.id, known));
  const [projectsCollapsed, setProjectsCollapsed] = useState(() => {
    try {
      return localStorage.getItem(`tabula.sidebar.projectsCollapsed.${me.id}`) === '1';
    } catch {
      return false;
    }
  });
  const tableId = route.name === 'table' ? route.tableId : null;
  const [openTables, setOpenTables] = useState<ReadonlySet<string>>(() => new Set(tableId ? [tableId] : []));

  // The current project is open, and opens as the route moves into it.
  useEffect(() => {
    if (!current) return;
    setExpanded((s) => (s.has(current) ? s : setSidebarProjectExpanded(me.id, current, true, s, known)));
  }, [current, me.id, knownKey]);

  // The open table expands; others keep whatever the user chose.
  useEffect(() => {
    if (tableId) setOpenTables((s) => (s.has(tableId) ? s : new Set([...s, tableId])));
  }, [tableId]);

  const query = filter.trim();
  const filtering = query.length > 0;
  const projectsOpen = !projectsCollapsed || filtering;
  const tree = ws && filtering ? filterTree(ws, query) : null;
  const favorites = ws && !filtering ? resolveFavorites(ws) : [];
  const shownTables = new Set(tree?.projects.flatMap((p) => p.tables.filter((t) => t.views.length > 0).map((t) => t.table.id)) ?? []);

  const rowEls = () => [...(body.current?.querySelectorAll<HTMLElement>('[data-filter-target]') ?? [])];

  // Folding cascades: a folded project folds its tables, and folding Projects folds every project.
  function toggleProject(id: string) {
    const folding = expanded.has(id);
    setExpanded((s) => setSidebarProjectExpanded(me.id, id, !s.has(id), s, known));
    if (folding) {
      const inside = new Set(ws?.tables.filter((t) => t.projectId === id).map((t) => t.id));
      setOpenTables((s) => new Set([...s].filter((t) => !inside.has(t))));
    }
  }

  function toggleProjects() {
    const next = !projectsCollapsed;
    try {
      localStorage.setItem(`tabula.sidebar.projectsCollapsed.${me.id}`, next ? '1' : '0');
    } catch {
      // Storage full or blocked: the choice still applies until reload.
    }
    setProjectsCollapsed(next);
    if (next) {
      setExpanded(clearSidebarExpandedProjects(me.id));
      setOpenTables(new Set());
    }
  }

  function toggleTable(id: string) {
    setOpenTables((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function onFilterKey(e: KeyboardEvent<HTMLInputElement>) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (filter) setFilter('');
      else input.current?.blur();
    } else if (e.key === 'ArrowDown' && filtering) {
      e.preventDefault();
      rowEls()[0]?.focus();
    } else if (e.key === 'Enter' && filtering && !e.nativeEvent.isComposing) {
      e.preventDefault();
      rowEls()[0]?.click();
    }
  }

  // Arrows walk the filter's rows; Esc goes back to the box.
  function onRowsKey(e: KeyboardEvent<HTMLDivElement>) {
    if (!filtering) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      input.current?.focus();
      return;
    }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const rows = rowEls();
    const i = rows.indexOf(document.activeElement as HTMLElement);
    if (i === -1) return;
    e.preventDefault();
    if (e.key === 'ArrowUp' && i === 0) input.current?.focus();
    else rows[Math.min(rows.length - 1, i + (e.key === 'ArrowDown' ? 1 : -1))]?.focus();
  }

  return (
    <div className="tb-panel">
      <div className="tb-panel__head">
        <Link href="/" className="tb-panel__logo" aria-label="Tablue home">
          <Glyph bits={LOGO} size={20} />
        </Link>
        <span className="tb-panel__title">Tablue</span>
        <button type="button" className="tb-icon-btn tb-panel__collapse" aria-label="Collapse sidebar" title={`Collapse sidebar (${MOD}\\)`} onClick={() => setSidebarCollapsed(true)}>
          <Icon name="panel" size="md" />
        </button>
      </div>

      <div className="tb-panel__filter">
        <span className="tb-filter">
          <Icon name="filter" size="sm" />
          <input
            ref={input}
            id="tb-sidebar-filter"
            className="tb-filter__input"
            aria-label="Filter the sidebar"
            placeholder="Filter…"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={onFilterKey}
          />
          {filter ? (
            <button type="button" className="tb-filter__clear" aria-label="Clear filter" onClick={() => { setFilter(''); input.current?.focus(); }}>
              <Icon name="close" size="xs" />
            </button>
          ) : (
            <kbd className="tb-filter__hint" aria-hidden="true">/</kbd>
          )}
        </span>
        <div className="tb-filter__status" aria-live="polite">
          {filtering && tree && tree.count > 0 && `${tree.count} ${tree.count === 1 ? 'match' : 'matches'}`}
        </div>
      </div>

      <div className="tb-panel__body" ref={body} onKeyDown={onRowsKey}>
        <button type="button" className="tb-nav-item" onClick={() => onSearch()}>
          <span className="tb-nav-item__icon"><Icon name="search" size="md" /></span>
          <span className="tb-nav-item__label">Search</span>
          <kbd className="tb-nav-item__key" aria-hidden="true">{MOD}K</kbd>
        </button>
        <Link href="/" className="tb-nav-item" aria-current={route.name === 'home' ? 'page' : undefined}>
          <span className="tb-nav-item__icon"><Icon name="home" size="md" /></span>
          <span className="tb-nav-item__label">Home</span>
        </Link>

        {favorites.length > 0 && (
          <section className="tb-panel__section" aria-labelledby="tb-sidebar-favorites">
            <h2 className="tb-panel__heading" id="tb-sidebar-favorites">
              <Icon name="star" size="xs" filled /> Favorites
            </h2>
            {favorites.map((f) => <FavoriteRow key={f.id} favorite={f} />)}
          </section>
        )}

        <section className="tb-panel__section" aria-labelledby="tb-sidebar-projects">
          <div className="tb-panel__heading-row">
            <h2 className="tb-panel__heading tb-panel__heading--projects">
              <button
                type="button"
                className="tb-panel__heading-toggle"
                aria-label={projectsOpen ? 'Collapse projects' : 'Expand projects'}
                aria-expanded={projectsOpen}
                aria-controls="tb-sidebar-project-list"
                disabled={filtering}
                onClick={toggleProjects}
              >
                <span className="tb-panel__heading-chevron" aria-hidden="true"><Icon name="chevron" size="xs" /></span>
                <span>Projects</span>
              </button>
            </h2>
            <button type="button" className="tb-icon-btn" aria-label="New project" title="New project" onClick={onNewProject}>
              <Icon name="plus" size="sm" />
            </button>
          </div>
          <div id="tb-sidebar-project-list" hidden={!projectsOpen}>
            {ws && (filtering && tree ? tree.projects.map((p) => (
              <ProjectGroup
                key={p.project.id}
                ws={ws}
                project={p.project}
                route={route}
                open
                onToggle={() => {}}
                expanded={shownTables}
                onToggleTable={() => {}}
                query={query}
                filtering
                entries={{ apps: p.apps, tables: p.tables }}
              />
            )) : ws.projects.map((p) => (
              <ProjectGroup
                key={p.id}
                ws={ws}
                project={p}
                route={route}
                open={expanded.has(p.id)}
                onToggle={() => toggleProject(p.id)}
                expanded={openTables}
                onToggleTable={toggleTable}
              />
            )))}
            {ws && !filtering && ws.projects.length === 0 && (
              <EmptyState compact glyph="000010000" title="No projects yet" action={{ label: 'New project', onClick: onNewProject }} />
            )}
            {filtering && tree && tree.count === 0 && (
              <div className="tb-filter__empty">
                <p>No tables or apps match “{query}”.</p>
                <button type="button" className="tb-btn tb-btn--sm" onClick={() => onSearch(query)}>Search everywhere</button>
              </div>
            )}
          </div>
        </section>
      </div>

      <div className="tb-panel__foot">
        <Link href="/settings" className="tb-nav-item" aria-current={route.name === 'settings' ? 'page' : undefined}>
          <span className="tb-nav-item__icon"><Icon name="settings" size="md" /></span>
          <span className="tb-nav-item__label">Settings</span>
        </Link>
        <Link href="/settings/account" className="tb-nav-item" aria-label={`${me.name}, account`}>
          <span className={`tb-avatar tb-avatar--sm tb-color-${me.color}`} aria-hidden="true">{me.initials}</span>
          <span className="tb-nav-item__label">{me.name}</span>
        </Link>
      </div>
    </div>
  );
}

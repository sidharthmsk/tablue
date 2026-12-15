import { useEffect, useRef, useState, type AnimationEvent, type KeyboardEvent, type MouseEvent } from 'react';
import type { User, Workspace } from '../../shared/types.ts';
import { navigate, type Route } from '../router.ts';
import { resolveFavorites } from '../stores/favorites.ts';
import { useStore } from '../stores/store.ts';
import { createProject } from '../stores/workspace.ts';
import { NameDialog } from '../ui/Dialog.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { useExitAnimation } from '../ui/useExitAnimation.ts';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Link } from '../ui/Link.tsx';
import { currentProject } from './sidebar/currentProject.ts';
import { FavoriteRow } from './sidebar/FavoriteRow.tsx';
import { filterTree } from './sidebar/filterTree.ts';
import { Highlight } from './sidebar/Highlight.tsx';
import { lastProject, rememberProject } from './sidebar/lastProject.ts';
import { sidebarOpen } from './sidebar/navOpen.ts';
import { ProjectItems } from './sidebar/ProjectItems.tsx';
import { ProjectMenu } from './sidebar/ProjectMenu.tsx';
import { MobileNavFoot } from './MobileNavFoot.tsx';
import { projectCount } from './sidebar/projectCount.ts';
import { projectGlyph } from './sidebar/projectGlyph.ts';

const NO_TABLES: ReadonlySet<string> = new Set();

/** The project a route sits in, or null on Home and Settings. */
function routeProject(route: Route, ws: Workspace): string | null {
  const id =
    route.name === 'table' ? ws.tables.find((t) => t.id === route.tableId)?.projectId
    : route.name === 'app' ? ws.apps.find((a) => a.id === route.appId)?.projectId
    : route.name === 'diagram' ? route.projectId
    : null;
  return id && ws.projects.some((p) => p.id === id) ? id : null;
}

/**
 * A phone's navigation, in place of the desktop sidebar's drawer: a full-page
 * sheet with one big filter at the top, favorites, the projects, and a foot of
 * Home, Settings, New project and you. A project opens its own page — its apps,
 * tables and views, its diagram and actions — with a back arrow, rather than
 * unfolding in place.
 */
export function MobileNav({ route, workspace: ws, me, focusFilter, onSearch }: {
  route: Route;
  workspace: Workspace | null;
  me: User;
  focusFilter: boolean;
  onSearch: (query?: string) => void;
}) {
  const open = useStore(sidebarOpen);
  const last = useStore(lastProject);
  const current = ws ? currentProject(route, ws, last) : last;
  useEffect(() => {
    if (ws) rememberProject(current);
  }, [ws, current]);
  const { mounted, closing, onAnimationEnd } = useExitAnimation(open);
  if (!mounted) return null;
  return <NavSheet route={route} ws={ws} me={me} current={current} focusFilter={focusFilter} onSearch={onSearch} closing={closing} onAnimationEnd={onAnimationEnd} />;
}

function NavSheet({ route, ws, me, current, focusFilter, onSearch, closing, onAnimationEnd }: {
  route: Route;
  ws: Workspace | null;
  me: User;
  current: string | null;
  focusFilter: boolean;
  onSearch: (query?: string) => void;
  closing: boolean;
  onAnimationEnd: (e: AnimationEvent<HTMLDivElement>) => void;
}) {
  const [filter, setFilter] = useState('');
  // The page you came from opens at its project; from Home or Settings, at the list.
  const [drill, setDrill] = useState<string | null>(() => (ws ? routeProject(route, ws) : null));
  const [openTables, setOpenTables] = useState<ReadonlySet<string>>(() => new Set(route.name === 'table' ? [route.tableId] : []));
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const [newProject, setNewProject] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const cameBack = useRef(false);

  const close = () => sidebarOpen.set(false);

  // A modal moves focus off the page behind it; only the "/" shortcut asks for the filter itself.
  useEffect(() => {
    if (closing) return;
    if (focusFilter) input.current?.focus();
    else sheet.current?.focus();
  }, [focusFilter, closing]);

  // Back out of a project: focus returns to the list it came from, not to the top of the page.
  useEffect(() => {
    if (drill !== null || !cameBack.current) return;
    list.current?.querySelector<HTMLElement>('[data-drill]')?.focus();
  }, [drill]);

  // A history entry under the sheet, so the back gesture closes it instead of leaving the page.
  useEffect(() => {
    if (!history.state?.tbNavSheet) history.pushState({ tbNavSheet: true }, '');
    let popped = false;
    const onPop = () => {
      popped = true;
      sidebarOpen.set(false);
    };
    window.addEventListener('popstate', onPop);
    return () => {
      window.removeEventListener('popstate', onPop);
      // Closed from the sheet rather than by Back: take its entry off again, so Back still leaves
      // the page. A turn later, so a StrictMode remount keeps the entry it has already pushed.
      setTimeout(() => {
        if (!popped && !sidebarOpen.get() && history.state?.tbNavSheet) history.back();
      }, 0);
    };
  }, []);

  const query = filter.trim();
  const filtering = query.length > 0;
  const tree = ws && filtering ? filterTree(ws, query) : null;
  const favorites = ws && !filtering ? resolveFavorites(ws) : [];
  const drilled = ws && !filtering && drill ? ws.projects.find((p) => p.id === drill) ?? null : null;
  const tableId = route.name === 'table' ? route.tableId : null;

  function toggleTable(id: string) {
    setOpenTables((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function onFilterKey(e: KeyboardEvent<HTMLInputElement>) {
    // Esc clears a filter first, and closes the sheet once there's nothing left to clear.
    if (e.key === 'Escape' && filter) {
      e.preventDefault();
      e.stopPropagation();
      setFilter('');
    }
  }

  /** Following a link closes the sheet, and takes its history entry so Back still leaves the page. */
  function onLinkClick(e: MouseEvent<HTMLDivElement>) {
    if (e.button !== 0 || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
    const a = (e.target as Element).closest?.('a[href]') as HTMLAnchorElement | null;
    const href = a?.getAttribute('href');
    if (!a || !href?.startsWith('/') || a.target || a.hasAttribute('download')) return;
    e.preventDefault();
    e.stopPropagation();
    close();
    navigate(href, { replace: true });
  }

  // Tab stays in the sheet while it is up: it covers the page it is over.
  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key !== 'Tab') return;
    const stops = sheet.current?.querySelectorAll<HTMLElement>('a[href], button:not(:disabled), input:not(:disabled)');
    if (!stops?.length) return;
    const first = stops[0];
    const last = stops[stops.length - 1];
    if (e.shiftKey && (document.activeElement === first || document.activeElement === sheet.current)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && document.activeElement === last) {
      e.preventDefault();
      first.focus();
    }
  }

  return (
    <div
      className="tb-navsheet"
      ref={sheet}
      role="dialog"
      aria-modal="true"
      aria-label="Workspace"
      tabIndex={-1}
      data-closing={closing ? '' : undefined}
      onAnimationEnd={onAnimationEnd}
      onClickCapture={onLinkClick}
      onKeyDown={onKeyDown}
    >
      <div className="tb-navsheet__bar">
        {drilled && (
          <button
            type="button"
            className="tb-icon-btn tb-navsheet__back"
            aria-label="Back to projects"
            onClick={() => {
              cameBack.current = true;
              setDrill(null);
            }}
          >
            <span className="tb-navsheet__chev tb-navsheet__chev--back"><Icon name="chevron" size="lg" /></span>
          </button>
        )}
        <span className="tb-navsheet__filter">
          <Icon name="filter" size="md" />
          <input
            ref={input}
            id="tb-sidebar-filter"
            className="tb-navsheet__input"
            type="text"
            aria-label="Filter projects, tables and apps"
            placeholder={drilled ? `Filter ${drilled.name}…` : 'Filter projects, tables, apps…'}
            autoComplete="off"
            autoCorrect="off"
            spellCheck={false}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            onKeyDown={onFilterKey}
          />
          {filter && (
            <button type="button" className="tb-filter__clear" aria-label="Clear filter" onClick={() => { setFilter(''); input.current?.focus(); }}>
              <Icon name="close" size="sm" />
            </button>
          )}
        </span>
        <button type="button" className="tb-icon-btn tb-navsheet__close" aria-label="Close navigation" onClick={close}>
          <Icon name="close" size="lg" />
        </button>
      </div>

      <div className="tb-navsheet__body">
        {filtering && tree ? (
          <>
            {tree.count > 0 && (
              <p className="tb-navsheet__status" aria-live="polite">{tree.count} {tree.count === 1 ? 'match' : 'matches'}</p>
            )}
            {tree.projects.map((p) => (
              <section key={p.project.id} className="tb-navsheet__section">
                <h2 className="tb-navsheet__heading"><Highlight text={p.project.name} query={query} /></h2>
                {ws && (
                  <ProjectItems
                    ws={ws}
                    project={p.project}
                    route={route}
                    apps={p.apps}
                    tables={p.tables}
                    expanded={NO_TABLES}
                    onToggleTable={() => {}}
                    query={query}
                    filtering
                  />
                )}
              </section>
            ))}
            {tree.count === 0 && (
              <div className="tb-filter__empty">
                <p>No tables or apps match “{query}”.</p>
                <button type="button" className="tb-btn tb-btn--sm" onClick={() => onSearch(query)}>Search everywhere</button>
              </div>
            )}
          </>
        ) : drilled && ws ? (
          <>
            <div className="tb-navsheet__title">
              <Glyph bits={projectGlyph(drilled, ws)} size={24} tile />
              <h2 className="tb-navsheet__title-text">{drilled.name}</h2>
              <button
                type="button"
                className="tb-icon-btn"
                aria-label={`More for ${drilled.name}`}
                aria-haspopup="menu"
                aria-expanded={menu !== null}
                onClick={(e) => setMenu(e.currentTarget)}
              >
                <Icon name="more" size="md" />
              </button>
            </div>
            <ProjectItems
              ws={ws}
              project={drilled}
              route={route}
              apps={ws.apps.filter((a) => a.projectId === drilled.id)}
              tables={ws.tables.filter((t) => t.projectId === drilled.id).map((table) => ({ table, views: [] }))}
              expanded={openTables}
              onToggleTable={toggleTable}
            />
            <h2 className="tb-navsheet__heading tb-navsheet__tools-heading">Project tools</h2>
            <Link href={`/p/${drilled.id}/diagram`} className="tb-nav-item tb-navsheet__diagram">
              <span className="tb-nav-item__icon"><Glyph bits="100010001" size={24} neutral /></span>
              <span className="tb-nav-item__label">Diagram</span>
            </Link>
            {ws.projects.some((p) => p.id !== drilled.id) && (
              <section className="tb-navsheet__section tb-navsheet__switch">
                <h2 className="tb-navsheet__heading">Switch project</h2>
                {ws.projects.filter((p) => p.id !== drilled.id).map((p) => (
                  <button key={p.id} type="button" className="tb-navsheet__row" onClick={() => setDrill(p.id)}>
                    <Glyph bits={projectGlyph(p, ws)} size={24} tile />
                    <span className="tb-navsheet__name">
                      <span className="tb-navsheet__label">{p.name}</span>
                      <span className="tb-navsheet__meta">{projectCount(ws, p.id)}</span>
                    </span>
                    <span className="tb-navsheet__chev"><Icon name="chevron" size="sm" /></span>
                  </button>
                ))}
              </section>
            )}
            {menu && <ProjectMenu ws={ws} project={drilled} anchor={menu} route={route} onClose={() => setMenu(null)} />}
          </>
        ) : (
          <>
            {favorites.length > 0 && (
              <section className="tb-navsheet__section">
                <h2 className="tb-navsheet__heading"><Icon name="star" size="xs" filled /> Favorites</h2>
                {favorites.map((f) => <FavoriteRow key={f.id} favorite={f} />)}
              </section>
            )}
            <section className="tb-navsheet__section">
              <div className="tb-navsheet__heading-row">
                <h2 className="tb-navsheet__heading">Projects</h2>
                <button type="button" className="tb-icon-btn" aria-label="New project" onClick={() => setNewProject(true)}>
                  <Icon name="plus" size="sm" />
                </button>
              </div>
              <div ref={list} className="tb-navsheet__list">
                {ws?.projects.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    className="tb-navsheet__row"
                    data-drill=""
                    aria-current={p.id === current ? 'true' : undefined}
                    onClick={() => setDrill(p.id)}
                  >
                    <Glyph bits={projectGlyph(p, ws)} size={24} tile />
                    <span className="tb-navsheet__name">
                      <span className="tb-navsheet__label">{p.name}</span>
                      <span className="tb-navsheet__meta">{projectCount(ws, p.id)}</span>
                    </span>
                    <span className="tb-navsheet__chev"><Icon name="chevron" size="sm" /></span>
                  </button>
                ))}
                {ws && ws.projects.length === 0 && (
                  <EmptyState compact glyph="000010000" title="No projects yet" action={{ label: 'New project', onClick: () => setNewProject(true) }} />
                )}
              </div>
            </section>
          </>
        )}
      </div>

      <MobileNavFoot route={route} me={me} />

      {newProject && (
        <NameDialog
          title="New project"
          label="Project name"
          submitLabel="Create project"
          onClose={() => setNewProject(false)}
          onSubmit={async (name) => {
            const id = await createProject(name);
            rememberProject(id);
            setDrill(id);
          }}
        />
      )}
    </div>
  );
}

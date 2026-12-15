import { useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { AppDialog } from '../apps/AppDialog.tsx';
import { TemplateDialog } from '../apps/TemplateDialog.tsx';
import type { AppSummary, Project, Table, User, Workspace } from '../../shared/types.ts';
import { asApiError } from '../api.ts';
import { indexAt } from '../kanban/drop.ts';
import { navigate } from '../router.ts';
import { HomeSearch } from '../search/HomeSearch.tsx';
import { showToast } from '../stores/toasts.ts';
import { rememberProject } from './sidebar/lastProject.ts';
import { projectGlyph } from './sidebar/projectGlyph.ts';
import { createProject, createTable, moveApp, moveProject, moveTable, moveTableInto, moveTo } from '../stores/workspace.ts';
import { NameDialog } from '../ui/Dialog.tsx';
import { startDrag } from '../ui/drag.ts';
import { Icon } from '../ui/Icon.tsx';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { GlyphLoader } from '../ui/glyph/GlyphLoader.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { PRESETS } from '../ui/glyph/bits.ts';
import { viewGlyph } from '../ui/viewGlyph.ts';
import { ItemGlyph } from '../ui/ItemGlyph.tsx';
import { Link } from '../ui/Link.tsx';
import { HomeFavorites } from './HomeFavorites.tsx';
import { HomeApp } from './HomeApp.tsx';

type Pop = { kind: 'newProject' } | { kind: 'newTable' | 'newApp' | 'template'; project: Project } | null;

/** A project, table or app being dragged, and where it would land among its siblings. */
interface Drag {
  kind: 'project' | 'table' | 'app';
  id: string;
  index: number;
  /** For a table: the project it would land in, which can be another one. */
  projectId?: string;
}

/** A project box on Home as a table drag sees it: its extent, and the middles of its other tables. */
interface DropBox {
  projectId: string;
  bottom: number;
  mids: number[];
  /** Folded: a table dropped here goes last. */
  folded: boolean;
  count: number;
}

function greeting(now: Date): string {
  const h = now.getHours();
  return h < 5 ? 'Good evening' : h < 12 ? 'Good morning' : h < 17 ? 'Good afternoon' : 'Good evening';
}

export function Home({ me, workspace }: { me: User; workspace: Workspace | null }) {
  const [pop, setPop] = useState<Pop>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const list = useRef<HTMLDivElement>(null);
  // Folded projects show just their header. Every visit starts with them all folded.
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set());
  if (!workspace) return <GlyphLoader />;
  const now = new Date();
  const favorites = new Set(workspace.favorites);

  // While dragging, the list shows the item where it would land.
  const projectIds = workspace.projects.map((p) => p.id);
  const shownProjects = drag?.kind === 'project' ? moveTo(projectIds, drag.id, drag.index).order : projectIds;
  const projectById = new Map(workspace.projects.map((p) => [p.id, p]));

  function tablesOf(projectId: string): Table[] {
    const dragged = drag?.kind === 'table' ? drag.id : null;
    const tables = workspace!.tables.filter((t) => t.projectId === projectId && t.id !== dragged);
    if (!dragged || drag!.projectId !== projectId) return tables;
    const t = workspace!.tables.find((x) => x.id === dragged)!;
    return [...tables.slice(0, drag!.index), t, ...tables.slice(drag!.index)];
  }

  function appsOf(projectId: string): AppSummary[] {
    const apps = workspace!.apps.filter((a) => a.projectId === projectId);
    if (drag?.kind !== 'app' || !apps.some((a) => a.id === drag.id)) return apps;
    const byId = new Map(apps.map((a) => [a.id, a]));
    return moveTo(apps.map((a) => a.id), drag.id, drag.index).order.map((id) => byId.get(id)!);
  }

  /** Middles of the other items of this kind (and project, for tables and apps), top to bottom. */
  function centers(kind: Drag['kind'], id: string, scope?: string): number[] {
    const selector = kind === 'project' ? '[data-project]' : `[data-${kind}-of="${scope}"]`;
    return [...(list.current?.querySelectorAll<HTMLElement>(selector) ?? [])]
      .filter((el) => (kind === 'project' ? el.dataset.project : el.dataset[kind]) !== id)
      .map((el) => {
        const r = el.getBoundingClientRect();
        return r.top + r.height / 2;
      });
  }

  /**
   * Every project box and its tables, measured with the dragged row taken out, since the list
   * closes up behind it. A table can land in any project, folded ones included (#155).
   */
  function dropBoxes(source: HTMLElement, id: string): DropBox[] {
    const from = source.getBoundingClientRect();
    const lift = (y: number) => (y > from.top ? y - from.height : y);
    return [...(list.current?.querySelectorAll<HTMLElement>('[data-project]') ?? [])].map((box) => {
      const projectId = box.dataset.project!;
      const mids = [...box.querySelectorAll<HTMLElement>('[data-table]')]
        .filter((el) => el.dataset.table !== id)
        .map((el) => {
          const r = el.getBoundingClientRect();
          return lift(r.top + r.height / 2);
        });
      return {
        projectId,
        bottom: lift(box.getBoundingClientRect().bottom),
        mids,
        folded: !expanded.has(projectId),
        count: workspace!.tables.filter((t) => t.projectId === projectId && t.id !== id).length,
      };
    });
  }

  function beginTableDrag(e: ReactPointerEvent<HTMLElement>, id: string, projectId: string, index: number) {
    if (e.button !== 0) return;
    const source = e.currentTarget.closest<HTMLElement>('[data-table]')!;
    const boxes = dropBoxes(source, id);
    let cur: Drag = { kind: 'table', id, index, projectId };
    startDrag(e.nativeEvent, source, {
      onStart: () => setDrag(cur),
      onMove: (_x, y) => {
        const box = boxes.find((b) => y < b.bottom) ?? boxes[boxes.length - 1];
        const at = box.folded ? box.count : indexAt(box.mids, y);
        if (box.projectId === cur.projectId && at === cur.index) return;
        cur = { ...cur, projectId: box.projectId, index: at };
        setDrag(cur);
      },
      onDrop: () => {
        setDrag(null);
        const move =
          cur.projectId !== projectId ? moveTableInto(id, cur.projectId!, cur.index) : cur.index !== index ? moveTable(id, cur.index) : null;
        move?.catch((err) => showToast(asApiError(err).message));
      },
      onCancel: () => setDrag(null),
      scrollers: () => {
        const main = list.current?.closest<HTMLElement>('.tb-main');
        return main ? [main] : [];
      },
    });
  }

  function beginDrag(e: ReactPointerEvent<HTMLElement>, kind: 'project' | 'app', id: string, index: number, scope?: string) {
    if (e.button !== 0) return;
    const source = e.currentTarget.closest<HTMLElement>(`[data-${kind}]`)!;
    // Positions are measured once: the list rearranges as the pointer moves.
    const mids = centers(kind, id, scope);
    // Kept here too: React state lags a quick drag's only move.
    let cur: Drag = { kind, id, index };
    startDrag(e.nativeEvent, source, {
      onStart: () => setDrag(cur),
      onMove: (_x, y) => {
        const at = indexAt(mids, y);
        if (at === cur.index) return;
        cur = { ...cur, index: at };
        setDrag(cur);
      },
      onDrop: () => {
        setDrag(null);
        if (cur.index === index) return;
        const move = kind === 'project' ? moveProject(id, cur.index) : moveApp(id, cur.index);
        move.catch((err) => showToast(asApiError(err).message));
      },
      onCancel: () => setDrag(null),
      scrollers: () => {
        const main = list.current?.closest<HTMLElement>('.tb-main');
        return main ? [main] : [];
      },
    });
  }

  /** Up and Down (with or without Alt) on a focused handle move its project or table one place (#27). */
  function handleKey(e: ReactKeyboardEvent<HTMLElement>, kind: Drag['kind'], id: string, index: number, count: number) {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    const to = index + (e.key === 'ArrowUp' ? -1 : 1);
    if (to < 0 || to >= count) return;
    const move = kind === 'project' ? moveProject(id, to) : kind === 'table' ? moveTable(id, to) : moveApp(id, to);
    move.catch((err) => showToast(asApiError(err).message));
  }

  return (
    <div className="tb-page tb-page--centered tb-home">
      <header className="tb-home__hero">
        <span className="tb-home__date">{now.toLocaleDateString(undefined, { weekday: 'long', day: 'numeric', month: 'long' })}</span>
        <h1 className="tb-home__greeting">{greeting(now)}, {me.name.split(' ')[0]}</h1>
      </header>

      <HomeSearch workspace={workspace} />

      <HomeApp me={me} workspace={workspace} />

      <HomeFavorites workspace={workspace} />

      <section className="tb-section">
        <div className="tb-row tb-home__section-head">
          <h2 className="tb-section__title" style={{ flex: 1 }}>Projects</h2>
          <button className="tb-btn tb-btn--ghost tb-btn--sm" onClick={() => setPop({ kind: 'newProject' })}>
            <Icon name="plus" size="sm" />
            New project
          </button>
        </div>
        {workspace.projects.length === 0 ? (
          <EmptyState
            glyph={PRESETS[0]}
            title="No projects yet"
            body="A project groups related tables, like Clients and Invoices, and each table is a real Postgres table."
            action={{ label: 'New project', onClick: () => setPop({ kind: 'newProject' }) }}
          />
        ) : (
          <div className="tb-home__projects" ref={list}>
            {shownProjects.map((pid) => {
              const p = projectById.get(pid)!;
              const tables = tablesOf(p.id);
              const apps = appsOf(p.id);
              const lifted = drag?.kind === 'project' && drag.id === p.id;
              const folded = !expanded.has(p.id);
              // A table from another project would land here.
              const target = drag?.kind === 'table' && drag.projectId === p.id && !workspace.tables.some((t) => t.id === drag.id && t.projectId === p.id);
              const bodyId = `home-project-${p.id}`;
              return (
                <div
                  key={p.id}
                  data-project={p.id}
                  className={`tb-home-project${lifted ? ' tb-home-project--lifted' : ''}${folded ? ' tb-home-project--folded' : ''}${target ? ' tb-home-project--target' : ''}`}
                >
                  <div className="tb-home-project__head">
                    <span
                      className="tb-home__handle"
                      title="Drag, or focus and press Up or Down, to reorder"
                      role="button"
                      tabIndex={0}
                      aria-label={`Move ${p.name} up or down`}
                      onPointerDown={(e) => beginDrag(e, 'project', p.id, workspace.projects.findIndex((x) => x.id === p.id))}
                      onKeyDown={(e) => handleKey(e, 'project', p.id, workspace.projects.findIndex((x) => x.id === p.id), workspace.projects.length)}
                    >
                      <Icon name="drag" size="sm" />
                    </span>
                    <button
                      type="button"
                      className="tb-home-project__toggle"
                      aria-expanded={!folded}
                      aria-controls={bodyId}
                      title={folded ? `Show ${p.name}` : `Hide ${p.name}`}
                      onClick={() => setExpanded((s) => { const next = new Set(s); if (folded) next.add(p.id); else next.delete(p.id); return next; })}
                    >
                      <span className="tb-home-project__chevron" aria-hidden="true"><Icon name="chevron" size="sm" /></span>
                      <span className="tb-home-project__glyph"><Glyph bits={projectGlyph(p, workspace)} size={18} /></span>
                      <span className="tb-home-project__name">{p.name}</span>
                      <span className="tb-list__sub">
                        {tables.length === 1 ? '1 table' : `${tables.length} tables`}
                        {apps.length > 0 && ` · ${apps.length === 1 ? '1 app' : `${apps.length} apps`}`}
                      </span>
                    </button>
                    <button type="button" className="tb-icon-btn" aria-label={`New table in ${p.name}`} onClick={() => setPop({ kind: 'newTable', project: p })}>
                      <Icon name="plus" size="sm" />
                    </button>
                  </div>
                  {!folded && (
                    <div id={bodyId}>
                      {tables.map((t) => {
                        const views = workspace.views.filter((v) => v.tableId === t.id);
                        const tLifted = drag?.kind === 'table' && drag.id === t.id;
                        return (
                          <div key={t.id} data-table={t.id} data-table-of={p.id} className={tLifted ? 'tb-home-table tb-home-table--lifted' : 'tb-home-table'}>
                            <span
                              className="tb-home__handle"
                              title="Drag to reorder or to another project, or focus and press Up or Down"
                              role="button"
                              tabIndex={0}
                              aria-label={`Move ${t.name} up or down`}
                              onPointerDown={(e) =>
                                beginTableDrag(e, t.id, p.id, workspace.tables.filter((x) => x.projectId === p.id).findIndex((x) => x.id === t.id))
                              }
                              onKeyDown={(e) => {
                                const siblings = workspace.tables.filter((x) => x.projectId === p.id);
                                handleKey(e, 'table', t.id, siblings.findIndex((x) => x.id === t.id), siblings.length);
                              }}
                            >
                              <Icon name="drag" size="sm" />
                            </span>
                            <Link href={`/t/${t.id}`} className="tb-home-table__name">
                              <span className="tb-muted" style={{ display: 'flex' }}><ItemGlyph icon={t.icon} fallback="table" /></span>
                              {t.name}
                            </Link>
                            <span className="tb-home-table__views">
                              {views.map((v) => (
                                <Link
                                  key={v.id}
                                  href={`/t/${t.id}/${v.id}`}
                                  className={favorites.has(v.id) ? 'tb-view-chip tb-view-chip--favorite' : 'tb-view-chip'}
                                  title={favorites.has(v.id) ? `${v.name} (favorite)` : v.name}
                                >
                                  <Glyph bits={viewGlyph(v)} size={13} neutral />
                                  {v.name}
                                  {favorites.has(v.id) && <span className="tb-view-chip__star"><Icon name="star" size="xs" filled /></span>}
                                </Link>
                              ))}
                            </span>
                          </div>
                        );
                      })}
                      {apps.map((a) => {
                        const aLifted = drag?.kind === 'app' && drag.id === a.id;
                        return (
                          <div key={a.id} data-app={a.id} data-app-of={p.id} className={aLifted ? 'tb-home-table tb-home-table--lifted' : 'tb-home-table'}>
                            <span
                              className="tb-home__handle"
                              title="Drag, or focus and press Up or Down, to reorder"
                              role="button"
                              tabIndex={0}
                              aria-label={`Move ${a.name} up or down`}
                              onPointerDown={(e) =>
                                beginDrag(e, 'app', a.id, workspace.apps.filter((x) => x.projectId === p.id).findIndex((x) => x.id === a.id), p.id)
                              }
                              onKeyDown={(e) => {
                                const siblings = workspace.apps.filter((x) => x.projectId === p.id);
                                handleKey(e, 'app', a.id, siblings.findIndex((x) => x.id === a.id), siblings.length);
                              }}
                            >
                              <Icon name="drag" size="sm" />
                            </span>
                            <Link href={`/a/${a.id}`} className="tb-home-table__name">
                              <span className="tb-muted" style={{ display: 'flex' }}><ItemGlyph icon={a.icon} fallback="app" /></span>
                              {a.name}
                            </Link>
                            {a.description && <span className="tb-home-table__views tb-list__sub">{a.description}</span>}
                          </div>
                        );
                      })}
                      <div className="tb-row tb-home-project__adds">
                        <button type="button" className="tb-home-project__add" onClick={() => setPop({ kind: 'newTable', project: p })}>
                          <Icon name="plus" size="sm" />
                          Add table
                        </button>
                        {tables.length > 0 && (
                          <button type="button" className="tb-home-project__add" onClick={() => setPop({ kind: 'newApp', project: p })}>
                            <Icon name="app" size="sm" />
                            New app
                          </button>
                        )}
                        <button type="button" className="tb-home-project__add" onClick={() => setPop({ kind: 'template', project: p })}>
                          <Icon name="gallery" size="sm" />
                          From template
                        </button>
                      </div>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {pop?.kind === 'newProject' && (
        <NameDialog title="New project" label="Project name" submitLabel="Create project" onSubmit={async (name) => { rememberProject(await createProject(name)); }} onClose={() => setPop(null)} />
      )}
      {pop?.kind === 'newTable' && (
        <NameDialog
          title={`New table in ${pop.project.name}`}
          label="Table name"
          submitLabel="Create table"
          onClose={() => setPop(null)}
          onSubmit={async (name) => navigate(`/t/${await createTable(pop.project.id, name)}`)}
        />
      )}
      {pop?.kind === 'newApp' && <AppDialog mode={{ kind: 'new', projectId: pop.project.id }} onClose={() => setPop(null)} />}
      {pop?.kind === 'template' && <TemplateDialog projectId={pop.project.id} onClose={() => setPop(null)} />}
    </div>
  );
}

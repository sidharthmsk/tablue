import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import type { Project, Workspace } from '../../../shared/types.ts';
import type { Route } from '../../router.ts';
import { Glyph } from '../../ui/glyph/Glyph.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { Popover } from '../../ui/Popover.tsx';
import { ProjectItems } from './ProjectItems.tsx';
import { ProjectMenu } from './ProjectMenu.tsx';
import { projectCount, tableCount } from './projectCount.ts';
import { projectGlyph } from './projectGlyph.ts';

/**
 * A project opened from the collapsed rail: its apps and tables (folded out),
 * + New, and a foot of key hints. Nothing navigates until a row is picked.
 */
export function ProjectFlyout({ ws, project, anchor, route, onClose, onSwitchProject, side = 'right' }: {
  ws: Workspace;
  project: Project;
  anchor: HTMLElement;
  route: Route;
  onClose: () => void;
  /** P3's project crumb: a "Switch project…" row listing every project. */
  onSwitchProject?: (projectId: string) => void;
  /** Right of a rail tile, or below a breadcrumb. */
  side?: 'right' | 'below';
}) {
  const body = useRef<HTMLDivElement>(null);
  const [menu, setMenu] = useState<HTMLElement | null>(null);
  const [switching, setSwitching] = useState<HTMLElement | null>(null);
  const tables = ws.tables.filter((t) => t.projectId === project.id);
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() => new Set(tables.map((t) => t.id)));

  // Focus lands on the first row, not the head's controls.
  useEffect(() => {
    body.current?.querySelector<HTMLElement>('[data-nav-row]')?.focus({ preventScroll: true });
  }, []);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const rows = [...(body.current?.querySelectorAll<HTMLElement>('[data-nav-row], .tb-nav-item--add') ?? [])];
    if (rows.length === 0) return;
    e.preventDefault();
    const i = rows.indexOf(document.activeElement as HTMLElement);
    if (i === -1) rows[0].focus();
    else rows[(i + (e.key === 'ArrowDown' ? 1 : rows.length - 1)) % rows.length]?.focus();
  }

  return (
    <Popover anchor={anchor} side={side} label={project.name} className="tb-flyout" onClose={onClose}>
      <div onKeyDown={onKeyDown}>
        <div className="tb-flyout__head">
          <Glyph bits={projectGlyph(project, ws)} size={20} tile />
          <span className="tb-flyout__name">{project.name}</span>
          <span className="tb-flyout__count">{tableCount(ws, project.id)}</span>
          <button type="button" className="tb-icon-btn" aria-label={`More for ${project.name}`} aria-haspopup="menu" onClick={(e) => setMenu(e.currentTarget)}>
            <Icon name="more" size="sm" />
          </button>
        </div>
        {onSwitchProject && (
          <button
            type="button"
            className="tb-menu__item tb-flyout__switch"
            aria-haspopup="menu"
            aria-expanded={switching !== null}
            onClick={(e) => setSwitching(switching ? null : e.currentTarget)}
          >
            <span className="tb-menu__label">Switch project…</span>
            <Icon name="chevronRight" size="xs" />
          </button>
        )}
        {switching && (
          <ProjectPicker ws={ws} anchor={switching} current={project.id} onClose={() => setSwitching(null)} onPick={(id) => { setSwitching(null); onSwitchProject?.(id); }} />
        )}
        <div ref={body} className="tb-flyout__body tb-project__items">
          <ProjectItems
            ws={ws}
            project={project}
            route={route}
            apps={ws.apps.filter((a) => a.projectId === project.id)}
            tables={tables.map((table) => ({ table, views: [] }))}
            expanded={expanded}
            onToggleTable={(id) => setExpanded((s) => {
              const next = new Set(s);
              if (next.has(id)) next.delete(id);
              else next.add(id);
              return next;
            })}
          />
        </div>
        <footer className="tb-flyout__foot">
          <span><kbd className="tb-kbd">↑↓</kbd> move</span>
          <span><kbd className="tb-kbd">↵</kbd> open</span>
          <span><kbd className="tb-kbd">esc</kbd> close</span>
        </footer>
      </div>
      {menu && <ProjectMenu ws={ws} project={project} anchor={menu} route={route} onClose={() => setMenu(null)} />}
    </Popover>
  );
}

/** Every project, for the flyout's "Switch project…". */
function ProjectPicker({ ws, anchor, current, onClose, onPick }: {
  ws: Workspace;
  anchor: HTMLElement;
  current: string;
  onClose: () => void;
  onPick: (projectId: string) => void;
}) {
  return (
    <Popover anchor={anchor} label="Switch project" role="menu" className="tb-menu" onClose={onClose}>
      <div>
        {ws.projects.map((p) => (
          <button key={p.id} type="button" role="menuitem" className="tb-menu__item" aria-current={p.id === current ? 'true' : undefined} onClick={() => onPick(p.id)}>
            <span className="tb-menu__icon"><Glyph bits={projectGlyph(p, ws)} size={14} tile /></span>
            <span className="tb-menu__label">{p.name}</span>
            <span className="tb-muted">{projectCount(ws, p.id)}</span>
            {p.id === current && <Icon name="check" size="xs" />}
          </button>
        ))}
      </div>
    </Popover>
  );
}

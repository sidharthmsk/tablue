import { useEffect, useState } from 'react';
import type { User, Workspace } from '../../../shared/types.ts';
import type { Route } from '../../router.ts';
import { LOGO } from '../../ui/glyph/bits.ts';
import { Glyph } from '../../ui/glyph/Glyph.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { MOD } from '../../ui/keys.ts';
import { Link } from '../../ui/Link.tsx';
import { setSidebarCollapsed } from './collapsed.ts';
import { ProjectFlyout } from './ProjectFlyout.tsx';
import { ProjectMenu } from './ProjectMenu.tsx';
import { projectGlyph } from './projectGlyph.ts';

/**
 * The 56 px column shown when the sidebar is collapsed: logo, expand, search,
 * home, a glyph tile per project (a click opens its flyout, never navigates),
 * new project, settings and you.
 */
export function Rail({ route, ws, current, me, onSearch, onNewProject }: {
  route: Route;
  ws: Workspace | null;
  current: string | null;
  me: User;
  onSearch: () => void;
  onNewProject: () => void;
}) {
  const [flyout, setFlyout] = useState<{ id: string; anchor: HTMLElement } | null>(null);
  const [menu, setMenu] = useState<{ id: string; anchor: HTMLElement } | null>(null);
  const flyoutProject = flyout && ws?.projects.find((p) => p.id === flyout.id);
  const menuProject = menu && ws?.projects.find((p) => p.id === menu.id);

  // Picking something in the flyout navigates; the flyout goes with the page change.
  useEffect(() => setFlyout(null), [route]);

  return (
    <div className="tb-rail">
      <div className="tb-rail__top">
        <Link href="/" className="tb-rail__logo" aria-label="Tablue home">
          <Glyph bits={LOGO} size={22} />
        </Link>
      </div>
      <button type="button" className="tb-rail__btn" aria-label="Expand sidebar" title={`Expand sidebar (${MOD}\\)`} onClick={() => setSidebarCollapsed(false)}>
        <Icon name="panel" />
      </button>
      <button type="button" className="tb-rail__btn" aria-label="Search" title={`Search (${MOD}K)`} onClick={onSearch}>
        <Icon name="search" />
      </button>
      <Link href="/" className="tb-rail__btn" aria-label="Home" title="Home" aria-current={route.name === 'home' ? 'page' : undefined}>
        <Icon name="home" />
      </Link>
      <div className="tb-rail__sep" />
      <div className="tb-rail__projects">
        {ws?.projects.map((p) => {
          const open = flyout?.id === p.id;
          return (
            <button
              key={p.id}
              type="button"
              className="tb-rail__tile"
              aria-label={p.name}
              title={p.name}
              aria-current={p.id === current ? 'true' : undefined}
              aria-haspopup="dialog"
              aria-expanded={open}
              onClick={(e) => setFlyout(open ? null : { id: p.id, anchor: e.currentTarget })}
              onContextMenu={(e) => { e.preventDefault(); setMenu({ id: p.id, anchor: e.currentTarget }); }}
            >
              {ws && <Glyph bits={projectGlyph(p, ws)} size={20} />}
            </button>
          );
        })}
        <button type="button" className="tb-rail__btn tb-rail__add" aria-label="New project" title="New project" onClick={onNewProject}>
          <Icon name="plus" />
        </button>
      </div>
      <div className="tb-sidebar__spacer" />
      <Link href="/settings" className="tb-rail__btn" aria-label="Settings" title="Settings" aria-current={route.name === 'settings' ? 'page' : undefined}>
        <Icon name="settings" />
      </Link>
      <Link href="/settings/account" className="tb-rail__me" aria-label={`${me.name}, account`} title={me.name}>
        <span className={`tb-avatar tb-avatar--sm tb-color-${me.color}`} aria-hidden="true">{me.initials}</span>
      </Link>
      {flyout && flyoutProject && ws && (
        <ProjectFlyout ws={ws} project={flyoutProject} anchor={flyout.anchor} route={route} onClose={() => setFlyout(null)} />
      )}
      {menu && menuProject && ws && (
        <ProjectMenu ws={ws} project={menuProject} anchor={menu.anchor} route={route} onClose={() => setMenu(null)} />
      )}
    </div>
  );
}

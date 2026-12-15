import { useRef, useState } from 'react';
import type { ItemIcon, Project, ViewSummary, Workspace } from '../../shared/types.ts';
import { NewViewFlow } from '../grid/NewViewFlow.tsx';
import { navigate, type Route } from '../router.ts';
import { glyphIcon, setAppIcon, setTableIcon } from '../stores/workspace.ts';
import { GlyphPicker } from '../ui/glyph/GlyphPicker.tsx';
import { Glyph } from '../ui/glyph/Glyph.tsx';
import { glyphOf, TABLE_GLYPH } from '../ui/glyph/bits.ts';
import { Icon } from '../ui/Icon.tsx';
import { IconPicker } from '../ui/IconPicker.tsx';
import { Menu } from '../ui/Menu.tsx';
import { viewGlyph } from '../ui/viewGlyph.ts';
import { ProjectFlyout } from './sidebar/ProjectFlyout.tsx';
import { projectGlyph } from './sidebar/projectGlyph.ts';

/** The table or app this page shows. */
export interface CrumbItem {
  kind: 'table' | 'app';
  id: string;
  name: string;
  icon: ItemIcon | null;
}

type Pop =
  | { kind: 'project' | 'item' | 'view'; anchor: HTMLElement }
  | { kind: 'icon' | 'newView'; anchor: HTMLElement }
  | null;

/**
 * `Project ▾ / Table ▾ / View ▾` (or `Project ▾ / Diagram`). Every crumb opens
 * its siblings: the project flyout, the project's apps and tables, or the
 * table's views. Changing a table's or app's icon lives in its crumb's menu.
 */
export function Breadcrumb({ workspace, project, item, view, diagram, route }: {
  workspace: Workspace | null;
  project: Project | undefined;
  item?: CrumbItem;
  view?: Pick<ViewSummary, 'id' | 'name' | 'type' | 'icon'> | null;
  diagram?: boolean;
  route: Route;
}) {
  const [pop, setPop] = useState<Pop>(null);
  const [flyoutProject, setFlyoutProject] = useState<string | null>(null);
  const projectBtn = useRef<HTMLButtonElement>(null);
  const itemBtn = useRef<HTMLButtonElement>(null);
  const viewBtn = useRef<HTMLButtonElement>(null);
  const close = () => setPop(null);

  const shownProject = workspace?.projects.find((p) => p.id === (flyoutProject ?? project?.id)) ?? project;
  const apps = workspace && project ? workspace.apps.filter((a) => a.projectId === project.id) : [];
  const tables = workspace && project ? workspace.tables.filter((t) => t.projectId === project.id) : [];
  const views = workspace && item?.kind === 'table' ? workspace.views.filter((v) => v.tableId === item.id) : [];

  const openProject = (anchor: HTMLElement) => {
    setFlyoutProject(project?.id ?? null);
    setPop({ kind: 'project', anchor });
  };

  const itemMenu = item ? [
    ...apps.map((a) => ({
      label: a.name,
      icon: 'app' as const,
      checked: item.kind === 'app' && a.id === item.id,
      onSelect: () => navigate(`/a/${a.id}`),
    })),
    ...tables.map((t, i) => ({
      label: t.name,
      icon: 'table' as const,
      divider: i === 0 && apps.length > 0,
      checked: item.kind === 'table' && t.id === item.id,
      onSelect: () => navigate(`/t/${t.id}`),
    })),
    { label: 'Change icon…', divider: true, onSelect: () => setPop({ kind: 'icon', anchor: pop?.anchor ?? itemBtn.current! }) },
    ...(project ? [{ label: 'Switch project…', divider: true, onSelect: () => openProject(projectBtn.current!) }] : []),
  ] : [];

  const viewMenu = [
    ...views.map((v) => ({
      label: v.name,
      glyph: viewGlyph(v),
      checked: v.id === view?.id,
      onSelect: () => navigate(`/t/${item!.id}/${v.id}`),
    })),
    { label: 'New view…', icon: 'plus' as const, divider: true, onSelect: () => setPop({ kind: 'newView', anchor: viewBtn.current! }) },
  ];

  return (
    <nav className="tb-breadcrumb" aria-label="Breadcrumb">
      {project && (
        <>
          <button
            ref={projectBtn}
            type="button"
            className="tb-crumb tb-breadcrumb__hide-narrow"
            aria-haspopup="dialog"
            aria-expanded={pop?.kind === 'project'}
            onClick={(e) => (pop?.kind === 'project' ? close() : openProject(e.currentTarget))}
          >
            <Glyph bits={projectGlyph(project, workspace!)} size={20} tile />
            <span className="tb-crumb__name">{project.name}</span>
            <Icon name="chevron" size="xs" />
          </button>
          <span className="tb-crumb__sep tb-breadcrumb__hide-narrow" aria-hidden="true">/</span>
        </>
      )}

      {item && !project && (
        <>
          <span className="tb-crumb__static">Home</span>
          <span className="tb-crumb__sep" aria-hidden="true">/</span>
        </>
      )}

      {item && !view && (
        <h1 className="tb-header__title tb-crumb__heading">
          <button ref={itemBtn} type="button" className="tb-crumb" aria-haspopup="menu" aria-expanded={pop?.kind === 'item'} onClick={(e) => setPop(pop?.kind === 'item' ? null : { kind: 'item', anchor: e.currentTarget })}>
            <span className="tb-crumb__name">{item.name}</span>
            <Icon name="chevron" size="xs" />
          </button>
        </h1>
      )}
      {item && view && (
        <>
          <button ref={itemBtn} type="button" className="tb-crumb tb-crumb--table tb-breadcrumb__hide-narrow" aria-haspopup="menu" aria-expanded={pop?.kind === 'item'} onClick={(e) => setPop(pop?.kind === 'item' ? null : { kind: 'item', anchor: e.currentTarget })}>
            <span className="tb-crumb__name"><span className="tb-crumb__item-name">{item.name}</span><span className="tb-crumb__sep-inline"> / </span><span className="tb-crumb__view-inline">{view.name}</span></span>
            <Icon name="chevron" size="xs" />
          </button>
          <span className="tb-crumb__sep tb-breadcrumb__hide-narrow" aria-hidden="true">/</span>
        </>
      )}

      {item && view && (
        <h1 className="tb-header__title tb-crumb__heading">
          <button ref={viewBtn} type="button" className="tb-crumb tb-crumb--view" aria-haspopup="menu" aria-expanded={pop?.kind === 'view'} onClick={(e) => setPop(pop?.kind === 'view' ? null : { kind: 'view', anchor: e.currentTarget })}>
            <span className="tb-crumb__name">{view.name}</span>
            <Icon name="chevron" size="xs" />
          </button>
        </h1>
      )}
      {diagram && <h1 className="tb-header__title">Diagram</h1>}

      {pop?.kind === 'item' && (
        <Menu anchor={pop.anchor} label={item ? `${item.name} siblings` : 'Items'} onClose={close} items={itemMenu} />
      )}
      {pop?.kind === 'view' && (
        <Menu anchor={pop.anchor} label={`${view?.name ?? 'View'} actions`} onClose={close} items={viewMenu} />
      )}
      {pop?.kind === 'newView' && item && <NewViewFlow tableId={item.id} anchor={pop.anchor} onClose={close} />}
      {pop?.kind === 'icon' && item && (
        item.kind === 'table' ? (
          <GlyphPicker
            anchor={pop.anchor}
            title={item.name}
            current={glyphOf(item.icon, TABLE_GLYPH)}
            defaultBits={TABLE_GLYPH}
            defaultLabel="Table default"
            onPick={(bits) => void setTableIcon(item.id, glyphIcon(bits))}
            onClose={close}
          />
        ) : (
          <IconPicker anchor={pop.anchor} name={item.name} current={item.icon} fallback="app" onPick={(icon) => setAppIcon(item.id, icon)} onClose={close} />
        )
      )}
      {pop?.kind === 'project' && shownProject && workspace && (
        <ProjectFlyout
          key={shownProject.id}
          ws={workspace}
          project={shownProject}
          anchor={pop.anchor}
          route={route}
          side="below"
          onClose={close}
          onSwitchProject={setFlyoutProject}
        />
      )}
    </nav>
  );
}

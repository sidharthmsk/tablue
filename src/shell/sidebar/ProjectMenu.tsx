import { useEffect, useState } from 'react';
import type { Project, UpdateProjectRequest, Workspace } from '../../../shared/types.ts';
import { api } from '../../api.ts';
import { AppDialog } from '../../apps/AppDialog.tsx';
import { TemplateDialog } from '../../apps/TemplateDialog.tsx';
import { navigate, type Route } from '../../router.ts';
import { createTable, glyphIcon, loadWorkspace, setProjectIcon } from '../../stores/workspace.ts';
import { GlyphPicker } from '../../ui/glyph/GlyphPicker.tsx';
import { ConfirmDialog, NameDialog } from '../../ui/Dialog.tsx';
import { Menu } from '../../ui/Menu.tsx';
import { NamePopover } from '../../ui/NamePopover.tsx';
import { projectGlyph } from './projectGlyph.ts';

/** New table in a project, then open it. */
export function NewTableDialog({ project, onClose }: { project: Project; onClose: () => void }) {
  return (
    <NameDialog
      title={`New table in ${project.name}`}
      label="Table name"
      submitLabel="Create table"
      onClose={onClose}
      onSubmit={async (name) => {
        const id = await createTable(project.id, name);
        navigate(`/t/${id}`);
      }}
    />
  );
}

type Stage = 'menu' | 'closing' | 'rename' | 'icon' | 'newTable' | 'newApp' | 'template' | 'delete';

/**
 * A project's actions, opened from the switcher's ⋯ or a right-click on its rail tile:
 * New table, New app, New from template, Diagram, Change icon, Rename and Delete.
 * Each one's dialog replaces the menu.
 */
export function ProjectMenu({ ws, project, anchor, route, onClose }: {
  ws: Workspace;
  project: Project;
  anchor: HTMLElement;
  route: Route;
  onClose: () => void;
}) {
  const [stage, setStage] = useState<Stage>('menu');
  const tables = ws.tables.filter((t) => t.projectId === project.id);
  const apps = ws.apps.filter((a) => a.projectId === project.id);
  const contents = tables.length === 1 ? 'its table and every record in it' : `its ${tables.length} tables and every record in them`;
  const openHere =
    (route.name === 'table' && tables.some((t) => t.id === route.tableId)) ||
    (route.name === 'app' && apps.some((a) => a.id === route.appId)) ||
    (route.name === 'diagram' && route.projectId === project.id);

  // Menu closes itself before running an item, so closing waits a render: an item that opens a dialog replaces 'closing' first.
  useEffect(() => {
    if (stage === 'closing') onClose();
  }, [stage, onClose]);

  switch (stage) {
    case 'closing':
      return null;
    case 'menu':
      return (
        <Menu
          anchor={anchor}
          label={`${project.name} actions`}
          onClose={() => setStage((s) => (s === 'menu' ? 'closing' : s))}
          items={[
            { label: 'New table', onSelect: () => setStage('newTable') },
            ...(tables.length > 0 ? [{ label: 'New app', onSelect: () => setStage('newApp') }] : []),
            { label: 'New from template…', onSelect: () => setStage('template') },
            { label: 'Diagram', onSelect: () => { onClose(); navigate(`/p/${project.id}/diagram`); } },
            { label: 'Change icon…', onSelect: () => setStage('icon') },
            { label: 'Rename', onSelect: () => setStage('rename') },
            { label: 'Delete', danger: true, onSelect: () => setStage('delete') },
          ]}
        />
      );
    case 'newTable':
      return <NewTableDialog project={project} onClose={onClose} />;
    case 'newApp':
      return <AppDialog mode={{ kind: 'new', projectId: project.id }} onClose={onClose} />;
    case 'template':
      return <TemplateDialog projectId={project.id} onClose={onClose} />;
    case 'icon':
      return (
        <GlyphPicker
          anchor={anchor}
          title={project.name}
          current={projectGlyph(project, ws)}
          defaultBits={projectGlyph({ ...project, icon: null }, ws)}
          defaultLabel="Project default"
          onPick={(bits) => void setProjectIcon(project.id, glyphIcon(bits))}
          onClose={onClose}
        />
      );
    case 'rename':
      return (
        <NamePopover
          anchor={anchor}
          label="Project name"
          initial={project.name}
          submitLabel="Rename"
          onClose={onClose}
          onSubmit={async (name) => {
            await api('PATCH', `/projects/${project.id}`, { name } satisfies UpdateProjectRequest);
            await loadWorkspace();
          }}
        />
      );
    case 'delete':
      return (
        <ConfirmDialog
          title={`Delete ${project.name}?`}
          confirmLabel="Delete project"
          danger
          onClose={onClose}
          onConfirm={async () => {
            await api('DELETE', `/projects/${project.id}`);
            if (openHere) navigate('/', { replace: true });
            await loadWorkspace();
          }}
        >
          {tables.length === 0 ? 'This project has no tables.' : `This drops ${contents}.`}{apps.length > 0 && ` Its ${apps.length === 1 ? 'app is' : `${apps.length} apps are`} deleted too.`} This can't be undone.
        </ConfirmDialog>
      );
  }
}

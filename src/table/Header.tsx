import { useState, type MouseEvent } from 'react';
import type { Table, TableSchema, UpdateTableRequest, User, View, Workspace } from '../../shared/types.ts';
import { api } from '../api.ts';
import { navigate } from '../router.ts';
import { loadTable } from '../stores/tables.ts';
import { loadWorkspace, setFavorite } from '../stores/workspace.ts';
import { copyText } from '../ui/copyText.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';
import { ImportDialog } from '../import/ImportDialog.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Link } from '../ui/Link.tsx';
import { Menu } from '../ui/Menu.tsx';
import { NamePopover } from '../ui/NamePopover.tsx';
import { MoveTableDialog } from './MoveTableDialog.tsx';
import { Popover } from '../ui/Popover.tsx';
import { SidebarButton } from '../shell/Sidebar.tsx';
import { DocumentUpload } from '../documents/DocumentUpload.tsx';
import { isDocumentLibrary } from '../documents/library.ts';
import { Breadcrumb } from '../shell/Breadcrumbs.tsx';
import type { Route } from '../router.ts';
import { exportCsv } from './exportCsv.ts';
import { headerSlot } from './headerSlot.ts';

/** Stable, so the slot isn't cleared and reset on every render. */
function slotRef(el: HTMLDivElement | null) {
  headerSlot.set(el);
  return () => headerSlot.set(null);
}

type Pop = { kind: 'share' | 'menu' | 'rename'; anchor: HTMLElement } | { kind: 'delete' | 'import' | 'move' } | null;

export function Header({ table, schema, workspace, view, me, favorite, route }: {
  table: Table;
  schema: TableSchema;
  workspace: Workspace;
  view: View;
  me: User;
  favorite: boolean;
  route: Route;
}) {
  const [pop, setPop] = useState<Pop>(null);
  const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle');
  const close = () => setPop(null);
  const toggle = (kind: 'menu') => (e: MouseEvent<HTMLElement>) =>
    setPop(pop?.kind === kind ? null : { kind, anchor: e.currentTarget });
  const link = `${location.origin}/t/${table.id}/${view.id}`;
  const otherProjects = workspace.projects.filter((p) => p.id !== table.projectId);
  const project = workspace.projects.find((p) => p.id === table.projectId);

  return (
    <header className="tb-header">
      <SidebarButton />
      <Breadcrumb workspace={workspace} project={project} item={{ kind: 'table', id: table.id, name: table.name, icon: table.icon }} view={view} route={route} />
      <button type="button" className="tb-icon-btn" aria-label="Favorite" aria-pressed={favorite} onClick={() => setFavorite(table.id, !favorite)}>
        <Icon name="star" size="sm" filled={favorite} />
      </button>
      <div className="tb-header__spacer" />
      <div className="tb-header__controls" ref={slotRef}>
        {isDocumentLibrary(schema, workspace) && <DocumentUpload schema={schema} view={view} me={me} />}
      </div>
      <button type="button" className="tb-icon-btn tb-header__table-actions" aria-label="Table actions" aria-haspopup="menu" onClick={toggle('menu')}>
        <Icon name="more" />
      </button>

      {pop?.kind === 'share' && (
        <Popover anchor={pop.anchor} label="Share" onClose={() => { close(); setCopy('idle'); }}>
          <div className="tb-stack tb-popover__body">
            <p className="tb-muted">People in this workspace can open this view with the link.</p>
            {copy === 'failed' ? (
              <input className="tb-input" readOnly value={link} aria-label="Link to this view" onFocus={(e) => e.target.select()} />
            ) : (
              <button type="button" className="tb-btn tb-btn--primary" onClick={async () => setCopy((await copyText(link)) ? 'copied' : 'failed')}>
                {copy === 'copied' ? 'Link copied' : 'Copy link'}
              </button>
            )}
            {me.role === 'admin' && <Link href="/settings/invite" onClick={close}>Invite people</Link>}
          </div>
        </Popover>
      )}
      {pop?.kind === 'menu' && (
        <Menu
          anchor={pop.anchor}
          label="Table actions"
          onClose={close}
          items={[
            { label: 'Share…', onSelect: () => setPop({ kind: 'share', anchor: pop.anchor }) },
            { label: 'Import CSV…', onSelect: () => setPop({ kind: 'import' }) },
            { label: 'Export view as CSV', onSelect: () => void exportCsv(view) },
            { label: 'Rename table', onSelect: () => setPop({ kind: 'rename', anchor: pop.anchor }) },
            ...(otherProjects.length > 0 ? [{ label: 'Move to project…', onSelect: () => setPop({ kind: 'move' }) }] : []),
            { label: 'Delete table', danger: true, onSelect: () => setPop({ kind: 'delete' }) },
          ]}
        />
      )}
      {pop?.kind === 'rename' && (
        <NamePopover
          anchor={pop.anchor}
          label="Table name"
          initial={table.name}
          submitLabel="Rename"
          onClose={close}
          onSubmit={async (name) => {
            await api('PATCH', `/tables/${table.id}`, { name } satisfies UpdateTableRequest);
            await Promise.all([loadWorkspace(), loadTable(table.id)]);
          }}
        />
      )}
      {pop?.kind === 'move' && <MoveTableDialog table={table} projects={otherProjects} onClose={close} />}
      {pop?.kind === 'import' && <ImportDialog schema={schema} workspace={workspace} onClose={close} />}
      {pop?.kind === 'delete' && (
        <ConfirmDialog
          title={`Delete ${table.name}?`}
          confirmLabel="Delete table"
          danger
          onClose={close}
          onConfirm={async () => {
            await api('DELETE', `/tables/${table.id}`);
            navigate('/', { replace: true });
            await loadWorkspace();
          }}
        >
          This drops the table and every record in it. Link fields in other tables that point to it are deleted too. This can't be undone.
        </ConfirmDialog>
      )}
    </header>
  );
}

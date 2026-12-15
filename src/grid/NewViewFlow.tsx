import { useState } from 'react';
import type { CreateViewRequest, View, ViewType } from '../../shared/types.ts';
import { api } from '../api.ts';
import { navigate } from '../router.ts';
import { loadTable } from '../stores/tables.ts';
import { loadWorkspace } from '../stores/workspace.ts';
import { Menu } from '../ui/Menu.tsx';
import { NamePopover } from '../ui/NamePopover.tsx';

/**
 * The view-tabs add flow: a menu of view types, then a name. Shared with the
 * breadcrumb's "New view…" so the two offer the same thing.
 */
export function NewViewFlow({ tableId, anchor, onClose }: { tableId: string; anchor: HTMLElement; onClose: () => void }) {
  const [type, setType] = useState<ViewType | null>(null);
  if (type) {
    return (
      <NamePopover
        anchor={anchor}
        label={`New ${type} view`}
        submitLabel="Create view"
        onClose={onClose}
        onSubmit={async (name) => {
          const created = await api<View>('POST', `/tables/${tableId}/views`, { name, type } satisfies CreateViewRequest);
          await Promise.all([loadTable(tableId), loadWorkspace()]);
          navigate(`/t/${tableId}/${created.id}`);
        }}
      />
    );
  }
  return (
    <Menu
      anchor={anchor}
      label="New view"
      onClose={onClose}
      items={[
        { label: 'Grid view', icon: 'table', onSelect: () => setType('grid') },
        { label: 'Kanban view', icon: 'kanban', onSelect: () => setType('kanban') },
        { label: 'Gallery view', icon: 'gallery', onSelect: () => setType('gallery') },
        { label: 'Calendar view', icon: 'calendar', onSelect: () => setType('calendar') },
        { label: 'List view', icon: 'list', onSelect: () => setType('list') },
        { label: 'Form view', icon: 'form', onSelect: () => setType('form') },
      ]}
    />
  );
}

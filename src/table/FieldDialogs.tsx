import type { Field, UpdateFieldRequest } from '../../shared/types.ts';
import { api } from '../api.ts';
import { loadTable } from '../stores/tables.ts';
import { ConfirmDialog } from '../ui/Dialog.tsx';

/** A field change that needs confirming first. */
export type Pending =
  | { kind: 'change'; field: Field; body: UpdateFieldRequest; cleared: number }
  | { kind: 'delete'; field: Field };

export function FieldDialogs({ pending, tableId, onClose }: { pending: Pending | null; tableId: string; onClose: () => void }) {
  if (pending?.kind === 'change') {
    return (
      <ConfirmDialog
        title={`Change ${pending.field.name}?`}
        confirmLabel="Change field"
        danger
        onClose={onClose}
        onConfirm={async () => {
          await api('PATCH', `/fields/${pending.field.id}`, pending.body);
          await loadTable(tableId);
        }}
      >
        {pending.cleared === 1 ? '1 value' : `${pending.cleared.toLocaleString()} values`} can't be kept and will be cleared. This can't be undone.
      </ConfirmDialog>
    );
  }
  if (pending?.kind === 'delete') {
    return (
      <ConfirmDialog
        title={`Delete ${pending.field.name}?`}
        confirmLabel="Delete field"
        danger
        onClose={onClose}
        onConfirm={async () => {
          await api('DELETE', `/fields/${pending.field.id}`);
          await loadTable(tableId);
        }}
      >
        This drops its column and every value in it. This can't be undone.
      </ConfirmDialog>
    );
  }
  return null;
}

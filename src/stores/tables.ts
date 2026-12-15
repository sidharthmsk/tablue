import type { Field, ItemIcon, MoveRequest, TableSchema, UpdateViewRequest, ViewConfig } from '../../shared/types.ts';
import { api, asApiError } from '../api.ts';
import { applyMove } from '../ui/reorder.ts';
import { showToast } from './toasts.ts';
import { createStore, useStore } from './store.ts';
import { loadWorkspace } from './workspace.ts';

/** Fields and views per table, loaded when a table is opened. */
export const tables = createStore<Record<string, TableSchema>>({});

export async function loadTable(id: string) {
  const schema = await api<TableSchema>('GET', `/tables/${id}`);
  tables.set({ ...tables.get(), [id]: schema });
}

/** Shows a field change at once, such as reordered choices, before the server confirms it. */
export function setFieldLocally(tableId: string, field: Field) {
  const schema = tables.get()[tableId];
  if (!schema) return;
  tables.set({ ...tables.get(), [tableId]: { ...schema, fields: schema.fields.map((f) => (f.id === field.id ? field : f)) } });
}

export function useTable(id: string): TableSchema | undefined {
  return useStore(tables)[id];
}

// View settings save one at a time, in order, so the last change wins.
let saving: Promise<void> = Promise.resolve();
// The newest save queued for each view. Only a failure with nothing newer reloads.
const latest = new Map<string, number>();

/**
 * Changes a view's settings for everyone. The grid updates at once; if the
 * server refuses, a toast says why and the view's saved settings come back.
 */
export function updateViewConfig(tableId: string, viewId: string, patch: Partial<ViewConfig>) {
  const schema = tables.get()[tableId];
  const view = schema?.views.find((v) => v.id === viewId);
  if (!schema || !view) return;
  const config = { ...view.config, ...patch };
  tables.set({
    ...tables.get(),
    [tableId]: { ...schema, views: schema.views.map((v) => (v.id === viewId ? { ...v, config } : v)) },
  });
  const generation = (latest.get(viewId) ?? 0) + 1;
  latest.set(viewId, generation);
  saving = saving.then(async () => {
    try {
      await api('PATCH', `/views/${viewId}`, { config } satisfies UpdateViewRequest);
    } catch (e) {
      showToast(`Couldn't save the view: ${asApiError(e).message}`);
      // Restores just this view, and only if nothing newer is queued for it: a newer save carries
      // this change and sets the server state. A full reload would revert other views' pending saves.
      const fresh = await api<TableSchema>('GET', `/tables/${tableId}`).catch(() => null);
      if (!fresh || latest.get(viewId) !== generation) return;
      const current = tables.get()[tableId];
      const serverView = fresh.views.find((v) => v.id === viewId);
      if (!current || !serverView) return;
      tables.set({
        ...tables.get(),
        [tableId]: {
          ...current,
          views: current.views.map((v) => (v.id === viewId ? { ...v, config: serverView.config } : v)),
        },
      });
    }
  });
}

/**
 * Moves a field or view next to another of its table, for everyone (#27). The
 * table shows the new order at once; if the server refuses, a toast says why
 * and the saved order comes back.
 */
export async function moveInTable(tableId: string, kind: 'field' | 'view', id: string, body: MoveRequest) {
  const schema = tables.get()[tableId];
  if (!schema) return;
  if (kind === 'field') {
    const byId = new Map(schema.fields.map((f) => [f.id, f]));
    const fields = applyMove(schema.fields.map((f) => f.id), id, body).map((x) => byId.get(x)!);
    tables.set({ ...tables.get(), [tableId]: { ...schema, fields } });
  } else {
    const byId = new Map(schema.views.map((v) => [v.id, v]));
    const views = applyMove(schema.views.map((v) => v.id), id, body).map((x) => byId.get(x)!);
    tables.set({ ...tables.get(), [tableId]: { ...schema, views } });
  }
  try {
    await api('POST', `/${kind}s/${id}/move`, body);
  } catch (e) {
    showToast(`Couldn't move the ${kind}: ${asApiError(e).message}`);
  }
  // Home and the sidebar list views in order too.
  await Promise.all([loadTable(tableId), kind === 'view' ? loadWorkspace() : null]).catch(() => {});
}

/** Sets a view's glyph, or goes back to its type's glyph with null. The tabs read the table; the panel reads the workspace. */
export async function setViewIcon(tableId: string, viewId: string, icon: ItemIcon | null) {
  await api('PATCH', `/views/${viewId}`, { icon } satisfies UpdateViewRequest);
  await Promise.all([loadTable(tableId), loadWorkspace()]);
}

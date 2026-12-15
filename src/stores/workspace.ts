import type { CreateProjectRequest, CreateTableRequest, ItemIcon, MoveRequest, MoveTableRequest, Project, TableSchema, UpdateAppRequest, UpdateProjectRequest, UpdateTableRequest, Workspace } from '../../shared/types.ts';
import { api } from '../api.ts';
import { createStore } from './store.ts';

export const workspace = createStore<Workspace | null>(null);

export async function loadWorkspace() {
  workspace.set(await api<Workspace>('GET', '/workspace'));
}

/** Creates a project and returns its ID. */
export async function createProject(name: string): Promise<string> {
  const project = await api<Project>('POST', '/projects', { name } satisfies CreateProjectRequest);
  await loadWorkspace();
  return project.id;
}

/** Creates a table and returns its ID. */
export async function createTable(projectId: string, name: string): Promise<string> {
  const schema = await api<TableSchema>('POST', `/projects/${projectId}/tables`, { name } satisfies CreateTableRequest);
  await loadWorkspace();
  return schema.table.id;
}

/** A glyph icon from its bits, or none (the default) from null. */
export function glyphIcon(bits: string | null): ItemIcon | null {
  return bits === null ? null : { kind: 'glyph', bits };
}

/** Sets a project's glyph, or goes back to its preset with null. */
export async function setProjectIcon(id: string, icon: ItemIcon | null) {
  await api('PATCH', `/projects/${id}`, { icon } satisfies UpdateProjectRequest);
  await loadWorkspace();
}

/** Sets a table's glyph, or goes back to the table glyph with null. */
export async function setTableIcon(id: string, icon: ItemIcon | null) {
  await api('PATCH', `/tables/${id}`, { icon } satisfies UpdateTableRequest);
  await loadWorkspace();
}

/** Sets an app's emoji or named icon, or removes it with null. */
export async function setAppIcon(id: string, icon: ItemIcon | null) {
  await api('PATCH', `/apps/${id}`, { icon } satisfies UpdateAppRequest);
  await loadWorkspace();
}


export async function setFavorite(targetId: string, on: boolean) {
  await api(on ? 'PUT' : 'DELETE', `/favorites/${targetId}`);
  await loadWorkspace();
}

/** `id` moved to `index` among `ids` (counted without it), and the request that puts it there. */
export function moveTo(ids: readonly string[], id: string, index: number): { order: string[]; body: MoveRequest } {
  const rest = ids.filter((x) => x !== id);
  const order = [...rest.slice(0, index), id, ...rest.slice(index)];
  const body: MoveRequest = index > 0 ? { after: rest[index - 1] } : rest.length > 0 ? { before: rest[0] } : {};
  return { order, body };
}

/** Moves a project to `index` among the others, showing it there right away. */
export async function moveProject(id: string, index: number) {
  const ws = workspace.get();
  if (!ws) return;
  const { order, body } = moveTo(ws.projects.map((p) => p.id), id, index);
  const byId = new Map(ws.projects.map((p) => [p.id, p]));
  workspace.set({ ...ws, projects: order.map((x) => byId.get(x)!) });
  try {
    await api('POST', `/projects/${id}/move`, body);
  } finally {
    await loadWorkspace();
  }
}

/** Moves a table to the end of another project's tables. */
export async function moveTableToProject(id: string, projectId: string) {
  await api('POST', `/tables/${id}/move-to-project`, { projectId } satisfies MoveTableRequest);
  await loadWorkspace();
}

/** Moves a table into another project at `index` among its tables, showing it there right away. */
export async function moveTableInto(id: string, projectId: string, index: number) {
  const ws = workspace.get();
  const table = ws?.tables.find((t) => t.id === id);
  if (!ws || !table) return;
  const siblings = ws.tables.filter((t) => t.projectId === projectId && t.id !== id);
  const { order, body } = moveTo([...siblings.map((t) => t.id), id], id, index);
  const byId = new Map([...siblings, table].map((t) => [t.id, { ...t, projectId }]));
  const others = ws.tables.filter((t) => t.projectId !== projectId && t.id !== id);
  workspace.set({ ...ws, tables: [...others, ...order.map((x) => byId.get(x)!)] });
  try {
    // The server puts it last; move it up only when it was dropped higher.
    await api('POST', `/tables/${id}/move-to-project`, { projectId } satisfies MoveTableRequest);
    if (index < siblings.length) await api('POST', `/tables/${id}/move`, body);
  } finally {
    await loadWorkspace();
  }
}

/** Moves a table to `index` among its project's other tables. */
export async function moveTable(id: string, index: number) {
  const ws = workspace.get();
  const table = ws?.tables.find((t) => t.id === id);
  if (!ws || !table) return;
  const siblings = ws.tables.filter((t) => t.projectId === table.projectId);
  const { order, body } = moveTo(siblings.map((t) => t.id), id, index);
  const byId = new Map(siblings.map((t) => [t.id, t]));
  const others = ws.tables.filter((t) => t.projectId !== table.projectId);
  workspace.set({ ...ws, tables: [...others, ...order.map((x) => byId.get(x)!)] });
  try {
    await api('POST', `/tables/${id}/move`, body);
  } finally {
    await loadWorkspace();
  }
}

/** Moves an app to `index` among its project's other apps. */
export async function moveApp(id: string, index: number) {
  const ws = workspace.get();
  const app = ws?.apps.find((a) => a.id === id);
  if (!ws || !app) return;
  const siblings = ws.apps.filter((a) => a.projectId === app.projectId);
  const { order, body } = moveTo(siblings.map((a) => a.id), id, index);
  const byId = new Map(siblings.map((a) => [a.id, a]));
  const others = ws.apps.filter((a) => a.projectId !== app.projectId);
  workspace.set({ ...ws, apps: [...others, ...order.map((x) => byId.get(x)!)] });
  try {
    await api('POST', `/apps/${id}/move`, body);
  } finally {
    await loadWorkspace();
  }
}

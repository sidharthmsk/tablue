import type { TokenLevel, Project, Scope, Table, TokenGrant } from '../../shared/types.ts';

/** What a token's access settings mean for each table, as the server works it out (#58). Mirrors `auth/token_access.rs`. */

export interface AccessSettings {
  scope: Scope;
  restricted: boolean;
  grants: TokenGrant[];
}

const RANK: Record<TokenLevel, number> = { none: 0, read: 1, write: 2, delete: 3 };

export const LEVEL_LABELS: Record<TokenLevel, string> = {
  none: 'Deny',
  read: 'Read',
  write: 'Read and write',
  delete: 'Write and delete',
};

/** A table's level from its project's grant and its own. A table's grant overrides its project's, but a deny always wins. */
export function resolve(project: TokenLevel | undefined, table: TokenLevel | undefined): TokenLevel {
  if (project === 'none' || table === 'none') return 'none';
  return table ?? project ?? 'none';
}

export interface TableAccess {
  table: Table;
  /** What the grants say. */
  granted: TokenLevel;
  /** After the server's delete switch. */
  level: TokenLevel;
  /** Where the level comes from. */
  source: 'workspace' | 'table' | 'project' | 'default';
}

/** Every table with what the token can do there. */
export function effectiveAccess(access: AccessSettings, tables: readonly Table[], deleteEnabled: boolean): TableAccess[] {
  const byProject = new Map<string, TokenLevel>();
  const byTable = new Map<string, TokenLevel>();
  for (const g of access.grants) {
    if (g.projectId) byProject.set(g.projectId, g.level);
    else if (g.tableId) byTable.set(g.tableId, g.level);
  }
  return tables.map((table) => {
    let granted: TokenLevel;
    let source: TableAccess['source'];
    if (!access.restricted) {
      granted = access.scope === 'read' ? 'read' : 'delete';
      source = 'workspace';
    } else {
      const p = byProject.get(table.projectId);
      const t = byTable.get(table.id);
      granted = resolve(p, t);
      source = t !== undefined && !(p === 'none' && t !== 'none') ? 'table' : p !== undefined ? 'project' : 'default';
    }
    const level = granted === 'delete' && !deleteEnabled ? 'write' : granted;
    return { table, granted, level, source };
  });
}

/** Tables the token can read, write and delete in, and those it can't see. A table that can be written is also in `read`. */
export function preview(rows: readonly TableAccess[]): Record<'read' | 'write' | 'delete' | 'hidden', Table[]> {
  const at = (min: TokenLevel) => rows.filter((r) => RANK[r.level] >= RANK[min] && r.level !== 'none').map((r) => r.table);
  return { read: at('read'), write: at('write'), delete: at('delete'), hidden: rows.filter((r) => r.level === 'none').map((r) => r.table) };
}

/** One line for the token list. */
export function summary(access: AccessSettings, tables: readonly Table[], deleteEnabled: boolean): string {
  if (!access.restricted) {
    if (access.scope === 'read') return 'Whole workspace · read only';
    return deleteEnabled ? 'Whole workspace · read, write and delete' : 'Whole workspace · read and write';
  }
  const p = preview(effectiveAccess(access, tables, deleteEnabled));
  const writeOnly = p.write.length - p.delete.length;
  const readOnly = p.read.length - p.write.length;
  const parts = [
    p.delete.length > 0 && `${p.delete.length} delete`,
    writeOnly > 0 && `${writeOnly} write`,
    readOnly > 0 && `${readOnly} read`,
  ].filter(Boolean);
  if (parts.length === 0) return 'No tables';
  const n = p.read.length;
  return `${n} ${n === 1 ? 'table' : 'tables'}: ${parts.join(', ')}`;
}

/** The grants with one project's or table's level set, or removed when `level` is null (a table then follows its project). */
export function setGrant(grants: readonly TokenGrant[], target: { projectId: string } | { tableId: string }, level: TokenLevel | null): TokenGrant[] {
  const same = (g: TokenGrant) => ('projectId' in target ? g.projectId === target.projectId : g.tableId === target.tableId);
  const rest = grants.filter((g) => !same(g));
  return level === null ? rest : [...rest, { ...target, level }];
}

/** Grants for projects and tables that no longer exist are dropped, so saving doesn't fail on them. */
export function liveGrants(grants: readonly TokenGrant[], projects: readonly Project[], tables: readonly Table[]): TokenGrant[] {
  const p = new Set(projects.map((x) => x.id));
  const t = new Set(tables.map((x) => x.id));
  return grants.filter((g) => (g.projectId ? p.has(g.projectId) : g.tableId ? t.has(g.tableId) : false));
}

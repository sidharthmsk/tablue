import type { AppSummary, Project, Table, ViewSummary, Workspace } from '../../../shared/types.ts';

/** A table and the views the filter shows under it. */
export interface FilteredTable {
  table: Table;
  views: ViewSummary[];
}

/** One project the filter keeps, with only the rows that match. */
export interface FilteredProject {
  project: Project;
  apps: AppSummary[];
  tables: FilteredTable[];
  /** The project name matched, so everything in it shows. */
  all: boolean;
}

export interface FilteredTree {
  projects: FilteredProject[];
  /** Apps, tables and views shown: not projects. */
  count: number;
}

/** The query's words, lower-cased; empty for a blank query. */
function words(query: string): string[] {
  return query.toLowerCase().split(/\s+/).filter(Boolean);
}

/**
 * Every word begins a word of the text: the start, or after a space, `›`, `-`
 * or `_`. The approved filter frame ("in" shows Invoices, Interview board,
 * Interviews, Incident desk and Incidents, but not Pipeline or all of Hiring)
 * settles this rather than any substring inside a word.
 */
function startsWords(text: string, qs: readonly string[]): boolean {
  const hay = text.toLowerCase();
  return qs.every((w) => {
    for (let at = hay.indexOf(w); at !== -1; at = hay.indexOf(w, at + 1)) {
      if (at === 0 || hay.lastIndexOf(' ', at) === at - 1 || ['›', '-', '_'].includes(hay[at - 1])) return true;
    }
    return false;
  });
}

function projectEntry(ws: Workspace, project: Project, qs: readonly string[]): FilteredProject | null {
  const name = project.name;
  // A project whose name starts a word with the query shows everything it holds: its apps and its tables.
  // A bare substring somewhere inside the name marks it, but narrows to matching rows (frame 2-filter).
  if (startsWords(name, qs)) {
    return {
      project,
      apps: ws.apps.filter((a) => a.projectId === project.id),
      tables: ws.tables.filter((t) => t.projectId === project.id).map((table) => ({ table, views: [] })),
      all: true,
    };
  }
  // Otherwise each row matches on its own name plus its project's name, and a
  // table stays when one of its views matches, showing that view under it.
  const apps = ws.apps.filter((a) => a.projectId === project.id && startsWords(`${a.name} ${name}`, qs));
  const tables = ws.tables
    .filter((t) => t.projectId === project.id)
    .flatMap((table): FilteredTable[] => {
      const tableHit = startsWords(`${table.name} ${name}`, qs);
      if (tableHit) return [{ table, views: [] }];
      const views = ws.views.filter((v) => v.tableId === table.id && startsWords(`${v.name} ${name}`, qs));
      return views.length > 0 ? [{ table, views }] : [];
    });
  if (apps.length === 0 && tables.length === 0) return null;
  return { project, apps, tables, all: false };
}

/**
 * The sidebar tree narrowed to `query`: case-insensitive substring matching,
 * every whitespace-separated word required. A matching project shows all of
 * its apps and tables; other projects show only matching rows, with matched
 * views under their table. A blank query returns the whole tree.
 */
export function filterTree(ws: Workspace, query: string): FilteredTree {
  const qs = words(query);
  const projects = ws.projects.flatMap((project): FilteredProject[] => {
    if (qs.length === 0) {
      return [{
        project,
        apps: ws.apps.filter((a) => a.projectId === project.id),
        tables: ws.tables.filter((t) => t.projectId === project.id).map((table) => ({
          table,
          views: ws.views.filter((v) => v.tableId === table.id),
        })),
        all: true,
      }];
    }
    const entry = projectEntry(ws, project, qs);
    return entry ? [entry] : [];
  });
  const count = projects.reduce(
    (n, p) => n + p.apps.length + p.tables.reduce((m, t) => m + 1 + t.views.length, 0),
    0,
  );
  return { projects, count };
}

/**
 * The character ranges of `text` matched by any word of `query`, merged and in
 * order, for wrapping in `<mark>`. Empty for a blank query.
 */
export function matchRanges(text: string, query: string): [number, number][] {
  const hay = text.toLowerCase();
  const ranges: [number, number][] = [];
  for (const word of words(query)) {
    let at = hay.indexOf(word);
    while (at !== -1) {
      ranges.push([at, at + word.length]);
      at = hay.indexOf(word, at + word.length);
    }
  }
  ranges.sort((a, b) => a[0] - b[0]);
  const merged: [number, number][] = [];
  for (const range of ranges) {
    const last = merged[merged.length - 1];
    if (last && range[0] <= last[1]) last[1] = Math.max(last[1], range[1]);
    else merged.push([...range]);
  }
  return merged;
}

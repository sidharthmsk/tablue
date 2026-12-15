import type { Field, Table } from '../../shared/types.ts';

/** Sizes the diagram is drawn with, in SVG units. */
export const NODE_WIDTH = 240;
export const HEADER_HEIGHT = 34;
export const ROW_HEIGHT = 24;
export const GAP_X = 120;
export const GAP_Y = 40;

export interface DiagramNode {
  table: Table;
  fields: Field[];
  /** Layer, left to right: a table sits right of every table that links to it, unless the links go round in a cycle. */
  rank: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface DiagramEdge {
  /** The link field, which lives on `from`. */
  field: Field;
  from: string;
  to: string;
  /** "N:1" when each record links to at most one record, "N:M" when it can link to many. */
  cardinality: 'N:1' | 'N:M';
}

export interface Diagram {
  nodes: DiagramNode[];
  edges: DiagramEdge[];
  width: number;
  height: number;
}

/** The fields to draw, primary first then in table order. Broken fields have no column, so they're left out. */
function drawnFields(fields: Field[]): Field[] {
  return fields.filter((f) => !f.broken).sort((a, b) => Number(b.primary) - Number(a.primary) || a.order - b.order);
}

/** Links between the given tables. A link to a table that isn't drawn (deleted, another project) is left out. */
export function linkEdges(tables: Table[], fieldsByTable: ReadonlyMap<string, Field[]>): DiagramEdge[] {
  const ids = new Set(tables.map((t) => t.id));
  const edges: DiagramEdge[] = [];
  for (const t of tables) {
    for (const f of drawnFields(fieldsByTable.get(t.id) ?? [])) {
      const to = f.options.linkTableId;
      if (f.type !== 'link' || !to || !ids.has(to)) continue;
      edges.push({ field: f, from: t.id, to, cardinality: f.options.single ? 'N:1' : 'N:M' });
    }
  }
  return edges;
}

/**
 * Layers by longest path, so links point left to right. Cycles are broken at
 * the link a depth-first walk (in table order) finds going back, and
 * self-links are ignored, so every input gives the same layers.
 */
export function ranks(ids: string[], edges: DiagramEdge[]): Map<string, number> {
  const out = new Map<string, string[]>();
  for (const id of ids) out.set(id, []);
  for (const e of edges) if (e.from !== e.to) out.get(e.from)?.push(e.to);

  // Depth-first: drop back edges to make a DAG, and collect a reverse post-order (a topological order).
  const state = new Map<string, 'open' | 'done'>();
  const dag = new Map<string, string[]>(ids.map((id) => [id, []]));
  const order: string[] = [];
  const visit = (id: string) => {
    state.set(id, 'open');
    for (const to of out.get(id) ?? []) {
      const s = state.get(to);
      if (s === 'open') continue; // back edge: closes a cycle
      dag.get(id)!.push(to);
      if (s === undefined) visit(to);
    }
    state.set(id, 'done');
    order.push(id);
  };
  for (const id of ids) if (!state.has(id)) visit(id);
  order.reverse();

  const rank = new Map<string, number>(ids.map((id) => [id, 0]));
  for (const id of order) {
    for (const to of dag.get(id)!) rank.set(to, Math.max(rank.get(to)!, rank.get(id)! + 1));
  }
  return rank;
}

/** Height of a table's box with `n` fields (an empty table still shows one row saying so). */
export function nodeHeight(n: number): number {
  return HEADER_HEIGHT + Math.max(n, 1) * ROW_HEIGHT + 8;
}

/**
 * The project's tables as boxes in layers, with link fields as edges. Within a
 * layer, tables start in sidebar order and two sweeps move each next to the
 * tables it links with (by average position), which keeps most lines short
 * and uncrossed. Layers are centred on the tallest.
 */
export function buildDiagram(tables: Table[], fieldsByTable: ReadonlyMap<string, Field[]>): Diagram {
  const sorted = [...tables].sort((a, b) => a.order - b.order || a.id.localeCompare(b.id));
  const edges = linkEdges(sorted, fieldsByTable);
  const rank = ranks(sorted.map((t) => t.id), edges);

  const layers: string[][] = [];
  for (const t of sorted) (layers[rank.get(t.id)!] ??= []).push(t.id);
  for (let i = 0; i < layers.length; i++) layers[i] ??= [];

  const neighbours = new Map<string, string[]>(sorted.map((t) => [t.id, []]));
  for (const e of edges) {
    if (e.from === e.to) continue;
    neighbours.get(e.from)!.push(e.to);
    neighbours.get(e.to)!.push(e.from);
  }
  const position = new Map<string, number>();
  const index = () => layers.forEach((l) => l.forEach((id, i) => position.set(id, i)));
  index();
  const sweep = (from: number, to: number, step: number) => {
    for (let r = from; step > 0 ? r < to : r > to; r += step) {
      const fixed = new Set(layers[r - step] ?? []);
      const key = new Map<string, number>();
      for (const id of layers[r]) {
        const ps = neighbours.get(id)!.filter((n) => fixed.has(n)).map((n) => position.get(n)!);
        key.set(id, ps.length ? ps.reduce((a, b) => a + b, 0) / ps.length : position.get(id)!);
      }
      // Stable: ties keep their order.
      layers[r] = layers[r].map((id, i) => ({ id, i })).sort((a, b) => key.get(a.id)! - key.get(b.id)! || a.i - b.i).map((x) => x.id);
      index();
    }
  };
  sweep(1, layers.length, 1);
  sweep(layers.length - 2, -1, -1);

  const byId = new Map(sorted.map((t) => [t.id, t]));
  const heights = layers.map((l) => l.map((id) => nodeHeight(drawnFields(fieldsByTable.get(id) ?? []).length)));
  const columnHeight = heights.map((hs) => hs.reduce((a, b) => a + b, 0) + Math.max(hs.length - 1, 0) * GAP_Y);
  const tallest = Math.max(0, ...columnHeight);

  const nodes: DiagramNode[] = [];
  layers.forEach((layer, r) => {
    let y = (tallest - columnHeight[r]) / 2;
    layer.forEach((id, i) => {
      const fields = drawnFields(fieldsByTable.get(id) ?? []);
      nodes.push({ table: byId.get(id)!, fields, rank: r, x: r * (NODE_WIDTH + GAP_X), y, width: NODE_WIDTH, height: heights[r][i] });
      y += heights[r][i] + GAP_Y;
    });
  });
  const width = layers.length === 0 ? 0 : layers.length * NODE_WIDTH + (layers.length - 1) * GAP_X;
  return { nodes, edges, width, height: tallest };
}

export interface Point {
  x: number;
  y: number;
}

/**
 * Where an edge leaves its link field's row and where it meets the target's
 * header: from the right side when the target is to the right, else the left.
 * A self-link loops out of the right side and back into the header.
 */
export function edgeEnds(diagram: Diagram, edge: DiagramEdge): { start: Point; end: Point; side: 'right' | 'left' | 'self' } | null {
  const from = diagram.nodes.find((n) => n.table.id === edge.from);
  const to = diagram.nodes.find((n) => n.table.id === edge.to);
  if (!from || !to) return null;
  const row = from.fields.findIndex((f) => f.id === edge.field.id);
  const y = from.y + HEADER_HEIGHT + row * ROW_HEIGHT + ROW_HEIGHT / 2;
  const headerY = to.y + HEADER_HEIGHT / 2;
  if (from === to) return { start: { x: from.x + from.width, y }, end: { x: to.x + to.width, y: headerY }, side: 'self' };
  if (to.x > from.x) return { start: { x: from.x + from.width, y }, end: { x: to.x, y: headerY }, side: 'right' };
  if (to.x < from.x) return { start: { x: from.x, y }, end: { x: to.x + to.width, y: headerY }, side: 'left' };
  // Same layer (a broken cycle can't put them here, but two-way links can): leave and enter on the right.
  return { start: { x: from.x + from.width, y }, end: { x: to.x + to.width, y: headerY }, side: 'self' };
}

/** An SVG path for an edge: a smooth S-curve between layers, or a loop out to the right. */
export function edgePath(start: Point, end: Point, side: 'right' | 'left' | 'self'): string {
  if (side === 'self') {
    const out = Math.max(start.x, end.x) + 40;
    return `M${start.x},${start.y} C${out},${start.y} ${out},${end.y} ${end.x},${end.y}`;
  }
  const dx = Math.max(Math.abs(end.x - start.x) / 2, 40) * (side === 'right' ? 1 : -1);
  return `M${start.x},${start.y} C${start.x + dx},${start.y} ${end.x - dx},${end.y} ${end.x},${end.y}`;
}

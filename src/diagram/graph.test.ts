import { describe, expect, it } from 'vitest';
import type { Field, FieldOptions, FieldType, Table } from '../../shared/types.ts';
import { buildDiagram, edgeEnds, GAP_X, HEADER_HEIGHT, linkEdges, NODE_WIDTH, nodeHeight, ranks, ROW_HEIGHT } from './graph.ts';

const table = (id: string, order: number): Table => ({ id, projectId: 'prj_1', name: id.toUpperCase(), order, icon: null });
let n = 0;
const field = (tableId: string, type: FieldType, options: FieldOptions = {}, extra: Partial<Field> = {}): Field => ({
  id: `fld_${++n}`, tableId, name: `${type} ${n}`, type, options, primary: false, order: n, broken: false, ...extra,
});
const link = (from: string, to: string, single = false) => field(from, 'link', { linkTableId: to, single });

function schema(tables: Table[], extra: Field[]) {
  const map = new Map<string, Field[]>(tables.map((t) => [t.id, [field(t.id, 'text', {}, { primary: true })]]));
  for (const f of extra) map.get(f.tableId)!.push(f);
  return map;
}

describe('linkEdges', () => {
  it('turns link fields into edges with their cardinality', () => {
    const ts = [table('a', 0), table('b', 1)];
    const one = link('a', 'b', true);
    const many = link('b', 'a');
    const edges = linkEdges(ts, schema(ts, [one, many]));
    expect(edges.map((e) => [e.from, e.to, e.cardinality, e.field.id])).toEqual([
      ['a', 'b', 'N:1', one.id],
      ['b', 'a', 'N:M', many.id],
    ]);
  });

  it('leaves out broken fields and links to tables not drawn', () => {
    const ts = [table('a', 0)];
    const edges = linkEdges(ts, schema(ts, [link('a', 'gone'), { ...link('a', 'a'), broken: true }, field('a', 'link', {})]));
    expect(edges).toEqual([]);
  });

  it('keeps self-links', () => {
    const ts = [table('a', 0)];
    expect(linkEdges(ts, schema(ts, [link('a', 'a')]))).toHaveLength(1);
  });
});

describe('ranks', () => {
  const edges = (pairs: [string, string][]) => {
    const ts = [...new Set(pairs.flat())].map((id, i) => table(id, i));
    return linkEdges(ts, schema(ts, pairs.map(([a, b]) => link(a, b))));
  };

  it('puts a table right of every table that links to it (longest path)', () => {
    const r = ranks(['a', 'b', 'c', 'd'], edges([['a', 'b'], ['b', 'c'], ['a', 'c'], ['d', 'c']]));
    expect(Object.fromEntries(r)).toEqual({ a: 0, b: 1, c: 2, d: 0 });
  });

  it('breaks cycles the same way every time and terminates', () => {
    const e = edges([['a', 'b'], ['b', 'c'], ['c', 'a']]);
    const r = ranks(['a', 'b', 'c'], e);
    expect(Object.fromEntries(r)).toEqual({ a: 0, b: 1, c: 2 });
    expect(Object.fromEntries(ranks(['a', 'b', 'c'], e))).toEqual(Object.fromEntries(r));
  });

  it('ignores self-links and gives isolated tables the first layer', () => {
    expect(Object.fromEntries(ranks(['a', 'z'], edges([['a', 'a']])))).toEqual({ a: 0, z: 0 });
  });
});

describe('buildDiagram', () => {
  it('lays tables out in layers without overlap, primary field first', () => {
    const ts = [table('c', 2), table('a', 0), table('b', 1), table('d', 3)];
    const text = field('a', 'number');
    const fields = schema(ts, [text, link('a', 'b', true), link('a', 'c'), link('b', 'c')]);
    // Primary given a later order still goes first.
    fields.get('a')![0].order = 99;
    const d = buildDiagram(ts, fields);
    const at = (id: string) => d.nodes.find((x) => x.table.id === id)!;
    expect(d.nodes.map((x) => [x.table.id, x.rank])).toEqual([['a', 0], ['d', 0], ['b', 1], ['c', 2]]);
    expect(at('a').fields[0].primary).toBe(true);
    expect(at('a').height).toBe(nodeHeight(4));
    expect(at('b').x).toBe(NODE_WIDTH + GAP_X);
    expect(d.width).toBe(3 * NODE_WIDTH + 2 * GAP_X);
    // No two boxes in a layer overlap.
    for (const x of d.nodes) {
      for (const y of d.nodes) {
        if (x === y || x.rank !== y.rank) continue;
        expect(x.y + x.height <= y.y || y.y + y.height <= x.y).toBe(true);
      }
    }
    expect(d.height).toBeGreaterThanOrEqual(Math.max(...d.nodes.map((x) => x.y + x.height)));
  });

  it('orders a layer next to the tables it links with', () => {
    // x and y in layer 0; q links from y, p from x. Sidebar order puts q above p, the sweep swaps them.
    const ts = [table('x', 0), table('y', 1), table('q', 2), table('p', 3)];
    const d = buildDiagram(ts, schema(ts, [link('x', 'p'), link('y', 'q')]));
    const layer1 = d.nodes.filter((x) => x.rank === 1).map((x) => x.table.id);
    expect(layer1).toEqual(['p', 'q']);
  });

  it('is empty for a project with no tables', () => {
    expect(buildDiagram([], new Map())).toEqual({ nodes: [], edges: [], width: 0, height: 0 });
  });

  it("starts an edge at its link field's row and ends at the target's header", () => {
    const ts = [table('a', 0), table('b', 1)];
    const text = field('a', 'text');
    const d = buildDiagram(ts, schema(ts, [text, link('a', 'b')]));
    const ends = edgeEnds(d, d.edges[0])!;
    const a = d.nodes[0];
    const b = d.nodes[1];
    expect(ends.side).toBe('right');
    expect(ends.start).toEqual({ x: a.x + NODE_WIDTH, y: a.y + HEADER_HEIGHT + 2 * ROW_HEIGHT + ROW_HEIGHT / 2 });
    expect(ends.end).toEqual({ x: b.x, y: b.y + HEADER_HEIGHT / 2 });
  });

  it('draws back links from the left side', () => {
    const ts = [table('a', 0), table('b', 1)];
    const d = buildDiagram(ts, schema(ts, [link('a', 'b'), link('b', 'a')]));
    expect(edgeEnds(d, d.edges[1])!.side).toBe('left');
  });
});

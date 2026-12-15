import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent, type WheelEvent } from 'react';
import type { Field, Workspace } from '../../shared/types.ts';
import { typeLabel } from '../../shared/fieldTypes.ts';
import { navigate } from '../router.ts';
import { SidebarButton } from '../shell/Sidebar.tsx';
import { Breadcrumb } from '../shell/Breadcrumbs.tsx';
import { loadTable, tables as tableStore } from '../stores/tables.ts';
import { createTable } from '../stores/workspace.ts';
import { useStore } from '../stores/store.ts';
import { NameDialog } from '../ui/Dialog.tsx';
import { EmptyState } from '../ui/glyph/EmptyState.tsx';
import { TABLE_GLYPH } from '../ui/glyph/bits.ts';
import { Icon } from '../ui/Icon.tsx';
import { buildDiagram, edgeEnds, edgePath, HEADER_HEIGHT, ROW_HEIGHT, type DiagramNode } from './graph.ts';

const MIN_ZOOM = 0.2;
const MAX_ZOOM = 2.5;
const PAD = 48;

type Camera = { x: number; y: number; zoom: number };

const clamp = (z: number) => Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z));

/**
 * A project's tables as an entity-relationship diagram (#46): each table a box
 * of its fields, each link field a line to the table it links to, labelled N:1
 * (one record) or N:M (many). Drag to pan, scroll or the buttons to zoom, and
 * click a table to open it.
 */
export function DiagramPage({ projectId, workspace }: { projectId: string; workspace: Workspace | null }) {
  const schemas = useStore(tableStore);
  const project = workspace?.projects.find((p) => p.id === projectId);
  const projectTables = useMemo(() => (workspace?.tables ?? []).filter((t) => t.projectId === projectId), [workspace, projectId]);
  const [failed, setFailed] = useState<string[]>([]);
  const [newTable, setNewTable] = useState(false);

  const tableKey = projectTables.map((t) => t.id).join(',');
  useEffect(() => {
    let live = true;
    void Promise.allSettled(projectTables.map((t) => loadTable(t.id))).then((results) => {
      if (live) setFailed(projectTables.filter((_, i) => results[i].status === 'rejected').map((t) => t.name));
    });
    return () => {
      live = false;
    };
    // Reload only when the project's tables change, not on every workspace refresh.
  }, [tableKey]);

  const loaded = projectTables.every((t) => schemas[t.id]);
  const diagram = useMemo(() => {
    const fields = new Map<string, Field[]>(projectTables.map((t) => [t.id, schemas[t.id]?.fields ?? []]));
    return buildDiagram(projectTables, fields);
  }, [projectTables, schemas]);
  const names = useMemo(() => new Map(projectTables.map((t) => [t.id, t.name])), [projectTables]);

  const box = useRef<HTMLDivElement>(null);
  const [camera, setCamera] = useState<Camera>({ x: PAD, y: PAD, zoom: 1 });
  const fitted = useRef(false);

  function fit() {
    const el = box.current;
    if (!el || diagram.nodes.length === 0) return;
    const zoom = clamp(Math.min(1, (el.clientWidth - 2 * PAD) / diagram.width, (el.clientHeight - 2 * PAD) / diagram.height));
    setCamera({ zoom, x: (el.clientWidth - diagram.width * zoom) / 2, y: Math.max(PAD, (el.clientHeight - diagram.height * zoom) / 2) });
  }
  useLayoutEffect(() => {
    if (!loaded || fitted.current || diagram.nodes.length === 0) return;
    fitted.current = true;
    fit();
  });

  /** Zooms by `factor` keeping the point (px, py) of the box still. */
  function zoomAt(factor: number, px: number, py: number) {
    setCamera((c) => {
      const zoom = clamp(c.zoom * factor);
      const k = zoom / c.zoom;
      return { zoom, x: px - (px - c.x) * k, y: py - (py - c.y) * k };
    });
  }
  function zoomCentre(factor: number) {
    const el = box.current;
    if (el) zoomAt(factor, el.clientWidth / 2, el.clientHeight / 2);
  }

  const drag = useRef<{ x: number; y: number; cx: number; cy: number; moved: boolean } | null>(null);
  function onPointerDown(e: PointerEvent<HTMLDivElement>) {
    if (e.button !== 0) return;
    drag.current = { x: e.clientX, y: e.clientY, cx: camera.x, cy: camera.y, moved: false };
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function onPointerMove(e: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    if (!d) return;
    const dx = e.clientX - d.x;
    const dy = e.clientY - d.y;
    if (!d.moved && Math.hypot(dx, dy) < 4) return;
    d.moved = true;
    setCamera((c) => ({ ...c, x: d.cx + dx, y: d.cy + dy }));
  }
  function onPointerUp(e: PointerEvent<HTMLDivElement>) {
    const d = drag.current;
    drag.current = null;
    if (d && !d.moved) {
      // A click, not a pan: open the table under it.
      const id = (document.elementFromPoint(e.clientX, e.clientY) as Element | null)?.closest('[data-table]')?.getAttribute('data-table');
      if (id) navigate(`/t/${id}`);
    }
  }
  function onWheel(e: WheelEvent<HTMLDivElement>) {
    const rect = e.currentTarget.getBoundingClientRect();
    zoomAt(Math.exp(-e.deltaY * 0.0015), e.clientX - rect.left, e.clientY - rect.top);
  }
  // React's wheel listener is passive; stop the page scrolling under the diagram.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const stop = (e: globalThis.WheelEvent) => e.preventDefault();
    el.addEventListener('wheel', stop, { passive: false });
    return () => el.removeEventListener('wheel', stop);
  }, []);

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    const step = 48;
    const moves: Record<string, [number, number]> = { ArrowLeft: [step, 0], ArrowRight: [-step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
    if (e.target !== e.currentTarget) return;
    if (moves[e.key]) {
      e.preventDefault();
      const [dx, dy] = moves[e.key];
      setCamera((c) => ({ ...c, x: c.x + dx, y: c.y + dy }));
    } else if (e.key === '+' || e.key === '=') zoomCentre(1.2);
    else if (e.key === '-') zoomCentre(1 / 1.2);
    else if (e.key === '0') fit();
  }

  const links = diagram.edges.length;
  return (
    <div className="tb-table-page">
      <header className="tb-header">
        <SidebarButton />
        <Breadcrumb workspace={workspace} project={project} diagram route={{ name: 'diagram', projectId }} />
        <span className="tb-muted tb-diagram__count">
          {projectTables.length} {projectTables.length === 1 ? 'table' : 'tables'} · {links} {links === 1 ? 'link' : 'links'}
        </span>
        <div className="tb-header__spacer" />
        <button type="button" className="tb-icon-btn" aria-label="Zoom out" onClick={() => zoomCentre(1 / 1.2)}>−</button>
        <span className="tb-muted tb-diagram__zoom" aria-live="polite">{Math.round(camera.zoom * 100)}%</span>
        <button type="button" className="tb-icon-btn" aria-label="Zoom in" onClick={() => zoomCentre(1.2)}><Icon name="plus" size="sm" /></button>
        <button type="button" className="tb-btn tb-btn--sm" onClick={fit}>Fit</button>
      </header>
      {!workspace ? null : !project ? (
        <div className="tb-page"><EmptyState glyph="000010000" title="This project doesn't exist" body="It may have been deleted." /></div>
      ) : projectTables.length === 0 ? (
        <div className="tb-page">
          <EmptyState glyph={TABLE_GLYPH} title={`${project.name} has no tables yet.`} action={{ label: 'New table', onClick: () => setNewTable(true) }} />
          {newTable && (
            <NameDialog
              title={`New table in ${project.name}`}
              label="Table name"
              submitLabel="Create table"
              onSubmit={async (name) => { navigate(`/t/${await createTable(projectId, name)}`); }}
              onClose={() => setNewTable(false)}
            />
          )}
        </div>
      ) : (
        <div
          ref={box}
          className="tb-diagram"
          tabIndex={0}
          aria-label={`Diagram of ${project.name}. Arrow keys pan, plus and minus zoom, 0 fits.`}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={onPointerUp}
          onPointerCancel={() => (drag.current = null)}
          onWheel={onWheel}
          onKeyDown={onKeyDown}
        >
          {failed.length > 0 && <p className="tb-form-error tb-diagram__note" role="alert">Couldn't load {failed.join(', ')}. Reload to try again.</p>}
          <svg className="tb-diagram__svg" role="group" aria-label={`${project.name}: ${projectTables.map((t) => t.name).join(', ')}`}>
            <defs>
              <marker id="tb-diagram-arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="8" markerHeight="8" orient="auto-start-reverse">
                <path d="M0,0 L10,5 L0,10 z" className="tb-diagram__arrow" />
              </marker>
            </defs>
            <g transform={`translate(${camera.x},${camera.y}) scale(${camera.zoom})`}>
              {diagram.edges.map((e) => {
                const ends = edgeEnds(diagram, e);
                if (!ends) return null;
                const mid = { x: (ends.start.x + ends.end.x) / 2 + (ends.side === 'self' ? 40 : 0), y: (ends.start.y + ends.end.y) / 2 };
                return (
                  <g key={e.field.id} className="tb-diagram__edge">
                    <title>{`${names.get(e.from)}.${e.field.name} → ${names.get(e.to)} (${e.cardinality === 'N:1' ? 'one record' : 'many records'})`}</title>
                    <path d={edgePath(ends.start, ends.end, ends.side)} markerEnd="url(#tb-diagram-arrow)" />
                    <rect x={mid.x - 18} y={mid.y - 10} width={36} height={20} rx={10} className="tb-diagram__badge" />
                    <text x={mid.x} y={mid.y + 4} textAnchor="middle" className="tb-diagram__badge-text">{e.cardinality}</text>
                  </g>
                );
              })}
              {diagram.nodes.map((n) => <TableBox key={n.table.id} node={n} names={names} loading={!schemas[n.table.id]} />)}
            </g>
          </svg>
        </div>
      )}
    </div>
  );
}

function TableBox({ node, names, loading }: { node: DiagramNode; names: Map<string, string>; loading: boolean }) {
  const { x, y, width, height } = node;
  const clip = (s: string, n: number) => (s.length > n ? `${s.slice(0, n - 1)}…` : s);
  return (
    <g
      className="tb-diagram__table"
      data-table={node.table.id}
      tabIndex={0}
      role="link"
      aria-label={`Open ${node.table.name}`}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          navigate(`/t/${node.table.id}`);
        }
      }}
    >
      <rect x={x} y={y} width={width} height={height} rx={8} className="tb-diagram__box" />
      <path d={`M${x},${y + HEADER_HEIGHT} h${width}`} className="tb-diagram__rule" />
      <text x={x + 12} y={y + 22} className="tb-diagram__title">{clip(node.table.name, 28)}</text>
      {node.fields.length === 0 && (
        <text x={x + 12} y={y + HEADER_HEIGHT + 16} className="tb-diagram__type">{loading ? 'Loading…' : 'No fields'}</text>
      )}
      {node.fields.map((f, i) => {
        const rowY = y + HEADER_HEIGHT + i * ROW_HEIGHT;
        const type = f.type === 'link'
          ? `${f.options.single ? '→' : '⇉'} ${clip(names.get(f.options.linkTableId ?? '') ?? 'table', 14)}`
          : f.primary ? `${typeLabel(f.type)} · primary` : typeLabel(f.type);
        return (
          <g key={f.id}>
            <title>{`${f.name}: ${typeLabel(f.type)}${f.primary ? ', primary field' : ''}`}</title>
            {f.primary && <rect x={x + 1} y={rowY + 1} width={width - 2} height={ROW_HEIGHT - 2} className="tb-diagram__primary" />}
            <text x={x + 12} y={rowY + 16} className={f.primary ? 'tb-diagram__field tb-diagram__field--primary' : 'tb-diagram__field'}>
              {clip(f.name, 17)}
            </text>
            <text x={x + width - 12} y={rowY + 16} textAnchor="end" className={f.type === 'link' ? 'tb-diagram__type tb-diagram__type--link' : 'tb-diagram__type'}>
              {type}
            </text>
          </g>
        );
      })}
    </g>
  );
}

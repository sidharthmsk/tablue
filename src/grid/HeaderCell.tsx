import { useRef } from 'react';
import type { SortDir } from '../../shared/types.ts';
import { FIELD_ICONS, Icon } from '../ui/Icon.tsx';
import type { Column } from './columns.ts';

/** A column header: opens the column menu, and its right edge resizes the column. */
export function HeaderCell({ col, sort, filtered = false, open, onOpen, onResize }: {
  col: Column;
  sort: SortDir | null;
  /** The view filters on this field. */
  filtered?: boolean;
  open: boolean;
  onOpen: (anchor: HTMLElement) => void;
  /** Called while dragging, then once with `done` when the drag ends. */
  onResize: (width: number, done: boolean) => void;
}) {
  const { field } = col;
  const drag = useRef<{ x: number; start: number; width: number } | null>(null);
  return (
    <>
      <button
        type="button"
        className={field.broken ? 'tb-col-btn tb-col-btn--broken' : 'tb-col-btn'}
        aria-haspopup="menu"
        aria-expanded={open}
        title={field.broken ? `${field.name}: its column is missing from Postgres` : field.name}
        onClick={(e) => onOpen(e.currentTarget)}
      >
        <span className="tb-col-btn__icon">
          <Icon name={field.broken ? 'warning' : FIELD_ICONS[field.type]} size="sm" />
        </span>
        {filtered && (
          <span className="tb-col-btn__filtered" title="Filtered">
            <Icon name="filter" size="xs" />
          </span>
        )}
        <span className="tb-col-btn__name">{field.name}</span>
        {sort && <Icon name={sort === 'asc' ? 'arrowUp' : 'arrowDown'} size="xs" />}
      </button>
      <div
        className="tb-col-resize"
        aria-hidden="true"
        onPointerDown={(e) => {
          e.preventDefault();
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { x: e.clientX, start: col.width, width: col.width };
        }}
        onPointerMove={(e) => {
          const d = drag.current;
          if (!d) return;
          d.width = Math.min(1000, Math.max(40, Math.round(d.start + e.clientX - d.x)));
          onResize(d.width, false);
        }}
        onPointerUp={() => {
          const d = drag.current;
          drag.current = null;
          if (d) onResize(d.width, true);
        }}
        onPointerCancel={() => {
          const d = drag.current;
          drag.current = null;
          if (d) onResize(d.start, true);
        }}
      />
    </>
  );
}

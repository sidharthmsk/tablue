import { Fragment, type MouseEvent, type PointerEvent, type ReactNode } from 'react';
import type { Choice } from '../../shared/types.ts';
import type { Column, RecordList, RecordScope } from '../stores/records.ts';
import { Icon } from '../ui/Icon.tsx';

export interface ColumnSpec {
  /** A choice ID, "empty" for No status, or "all" without a stack field. */
  key: string;
  choice: Choice | null;
  /** What the header says. */
  label: string;
  scope: RecordScope;
  column: Column | null;
}

/** One column: its header, cards, Load more and + New. The board owns the list and the dragging. */
export function KanbanColumn({ spec, list, ids, placeholder, lifted, empty, children, onMenu, onNew, onLoadMore, onHeaderPointerDown, onHeaderContextMenu, onMoveColumn }: {
  spec: ColumnSpec;
  list: RecordList;
  /** Card IDs as shown. */
  ids: readonly string[];
  /** While a pointer drag targets this column: where the gap goes. */
  placeholder: number | null;
  /** Its header is being dragged. */
  lifted: boolean;
  /** Said in an empty column's body, in place of nothing. */
  empty?: string;
  children: (id: string) => ReactNode;
  /** Without it, the header has no menu. */
  onMenu?: (anchor: HTMLElement) => void;
  /** `keyboard` is true when the button was pressed with a key, not a pointer. */
  onNew: (keyboard: boolean) => void;
  onLoadMore: () => void;
  onHeaderPointerDown?: (e: PointerEvent<HTMLElement>) => void;
  /** A right-click on the header: its menu opens over the column. */
  onHeaderContextMenu?: (e: MouseEvent<HTMLElement>) => void;
  /** Alt+Left and Alt+Right on the column's menu button move it among the columns. */
  onMoveColumn?: (dir: -1 | 1) => void;
}) {
  const { total, error } = list.store.get();
  const loaded = list.loadedIds().length;
  const gap = <div className="tb-card-gap" aria-hidden="true" />;
  return (
    <section
      className={lifted ? 'tb-kanban__col tb-kanban__col--lifted' : 'tb-kanban__col'}
      data-column={spec.key}
      data-choice={spec.choice?.id}
      aria-label={spec.key === 'all' ? 'Records' : spec.label}
    >
      {spec.key !== 'all' && (
        <header className={spec.choice ? 'tb-kanban__head tb-kanban__head--drag' : 'tb-kanban__head'} onPointerDown={onHeaderPointerDown} onContextMenu={onHeaderContextMenu}>
          <span className={`tb-tag tb-color-${spec.choice?.color ?? 'gray'}`}>{spec.label}</span>
          <span className="tb-kanban__count">{total?.toLocaleString() ?? ''}</span>
          {onMenu && (
            <button
              type="button"
              className="tb-icon-btn tb-kanban__menu"
              aria-label={`${spec.label} column actions`}
              aria-haspopup="menu"
              aria-keyshortcuts={onMoveColumn ? 'Alt+ArrowLeft Alt+ArrowRight' : undefined}
              title={onMoveColumn ? 'Actions · Alt+Left or Alt+Right moves this column' : undefined}
              onClick={(e) => onMenu(e.currentTarget)}
              onKeyDown={(e) => {
                if (!onMoveColumn || !e.altKey || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
                e.preventDefault();
                onMoveColumn(e.key === 'ArrowLeft' ? -1 : 1);
              }}
            >
              <Icon name="more" size="sm" />
            </button>
          )}
        </header>
      )}
      <div className="tb-kanban__cards">
        {ids.map((id, i) => (
          <Fragment key={id}>
            {placeholder === i && gap}
            {children(id)}
          </Fragment>
        ))}
        {placeholder !== null && placeholder >= ids.length && gap}
        {empty && total === 0 && ids.length === 0 && <p className="tb-muted tb-kanban__empty">{empty}</p>}
        {error ? (
          <div className="tb-kanban__note">
            <span>{error.message}</span>
            <button type="button" className="tb-btn tb-btn--sm" onClick={() => list.retry()}>Try again</button>
          </div>
        ) : total !== null && loaded < total ? (
          <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={onLoadMore}>Load more</button>
        ) : null}
      </div>
      <div className="tb-kanban__foot">
        <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost tb-kanban__new" onClick={(e) => onNew(e.detail === 0)}>
          <Icon name="plus" size="sm" />
          New
        </button>
      </div>
    </section>
  );
}

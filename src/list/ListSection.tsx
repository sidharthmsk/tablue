import type { KeyboardEvent, MouseEvent, PointerEvent, ReactNode } from 'react';
import type { AggregateResponse, CellValue, Field, TableRecord } from '../../shared/types.ts';
import { api } from '../api.ts';
import { CellContent } from '../grid/Cell.tsx';
import { canEdit, CellEditor } from '../grid/editors/CellEditor.tsx';
import { cellText, type CellContext } from '../grid/format.ts';
import { formatTotal } from '../grid/aggregates.ts';
import { cardTitle } from '../kanban/KanbanCard.tsx';
import type { ColumnSpec } from '../kanban/KanbanColumn.tsx';
import type { RecordList } from '../stores/records.ts';
import { useStore } from '../stores/store.ts';
import { useFetch } from '../stores/useFetch.ts';
import { FIELD_ICONS, Icon } from '../ui/Icon.tsx';

export type SelectMods = { shift?: boolean; meta?: boolean };

interface Props {
  spec: ColumnSpec;
  list: RecordList;
  primary: Field;
  fields: Field[];
  sumField: Field | null;
  ctx: CellContext;
  collapsed: boolean;
  draggingId: string | null;
  draggingFrom: string | null;
  dropIndex: number | null;
  editing: { id: string; field: string } | null;
  selected: ReadonlySet<string>;
  phone: boolean;
  selecting: boolean;
  onToggle: () => void;
  onAdd: () => void;
  onOpen: (id: string) => void;
  onEdit: (id: string, field: string | null) => void;
  onSave: (id: string, field: Field, value: CellValue, titles?: Record<string, string | null>) => void;
  onSelect: (id: string, mods: SelectMods) => void;
  onRowPointerDown: (e: PointerEvent<HTMLDivElement>, id: string) => void;
  /** A right-click on a row: the record's menu opens over it. */
  onRowContextMenu: (e: MouseEvent<HTMLDivElement>, id: string) => void;
  onTitleKeyDown: (e: KeyboardEvent<HTMLButtonElement>, id: string) => void;
  onLoadMore: () => void;
}

/** One section: header with its total, its rows, and the row that adds a record. */
export function ListSection({
  spec, list, primary, fields, sumField, ctx, collapsed, draggingId, draggingFrom, dropIndex,
  editing, selected, phone, selecting, onToggle, onAdd, onOpen, onEdit, onSave, onSelect, onRowPointerDown, onRowContextMenu, onTitleKeyDown, onLoadMore,
}: Props) {
  const state = useStore(list.store);
  const revision = useStore(list.cache.revision);
  const { total, error } = state;

  const scope = spec.scope;
  const totalsKey = JSON.stringify([list.cache.tableId, spec.key, scope.where, scope.search, sumField?.id, revision]);
  const sum = useFetch(sumField ? `${totalsKey}|sum` : null, () =>
    api<AggregateResponse>('POST', `/tables/${list.cache.tableId}/records/aggregate`, {
      where: scope.where,
      search: scope.search,
      items: [{ field: sumField!.id, fn: 'sum' }],
    }),
  );
  const ids = list.loadedIds().filter((id) => id !== draggingId);
  const sumText = sumField && sum.data ? formatTotal(sumField, 'sum', sum.data.values) : null;
  const shownRows = ids.length + (draggingFrom === spec.key ? 1 : 0);
  const indexOf = new Map(ids.map((id, i) => [id, i]));

  let placedGap = false;
  function gap(at: number) {
    if (dropIndex === null || placedGap || dropIndex > at) return null;
    placedGap = true;
    return <div className="tb-list__gap" aria-hidden="true" />;
  }

  const openRows = ids.filter((id) => list.cache.get(id));

  return (
    <section className="tb-list__section" data-column={spec.key} aria-label={spec.key === 'all' ? 'Records' : spec.label}>
      {spec.key !== 'all' && (
        <header className="tb-list__head">
          <button type="button" className="tb-list__fold" aria-expanded={!collapsed} onClick={onToggle}>
            <Icon name="chevron" size="sm" />
            <span className={spec.key === 'empty' ? 'tb-tag tb-list__nov' : `tb-tag tb-color-${spec.choice?.color ?? 'gray'}`}>{spec.label}</span>
            <span className="tb-list__count">{total === null ? '' : total.toLocaleString()}</span>
          </button>
          {sumText !== null && <span className="tb-list__sum">Sum <b>{sumText}</b></span>}
        </header>
      )}
      {!collapsed && (
        <>
          <div className="tb-list__rows">
            {openRows.map((id) => (
              <Row
                key={id}
                record={list.cache.get(id)!}
                primary={primary}
                fields={fields}
                ctx={ctx}
                offset={indexOf.get(id)!}
                editing={editing?.id === id ? editing.field : null}
                selected={selected.has(id)}
                phone={phone}
                selecting={selecting}
                dragging={draggingId === id}
                onOpen={() => onOpen(id)}
                onEdit={(field) => onEdit(id, field)}
                onSave={(field, value, titles) => onSave(id, field, value, titles)}
                onSelect={(mods) => onSelect(id, mods)}
                onPointerDown={(e) => onRowPointerDown(e, id)}
                onContextMenu={(e) => onRowContextMenu(e, id)}
                onTitleKeyDown={(e) => onTitleKeyDown(e, id)}
                gap={gap(indexOf.get(id)!)}
              />
            ))}
            {!placedGap && dropIndex !== null && <div className="tb-list__gap" aria-hidden="true" />}
          </div>
          {error ? (
            <div className="tb-kanban__note">
              <span>{error.message}</span>
              <button type="button" className="tb-btn tb-btn--sm" onClick={() => list.retry()}>Try again</button>
            </div>
          ) : total !== null && shownRows < total ? (
            <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost tb-list__more" onClick={onLoadMore}>Load more</button>
          ) : null}
          <button type="button" className="tb-list__addr" onClick={onAdd}>
            <Icon name="plus" size="sm" />
            Add a record
          </button>
        </>
      )}
    </section>
  );
}

/** One record: its select box and handle, the title, then its fields. */
function Row({ record, primary, fields, ctx, offset, editing, selected, phone, selecting, dragging, gap, onOpen, onEdit, onSave, onSelect, onPointerDown, onContextMenu, onTitleKeyDown }: {
  record: TableRecord;
  primary: Field;
  fields: Field[];
  ctx: CellContext;
  offset: number;
  editing: string | null;
  selected: boolean;
  phone: boolean;
  selecting: boolean;
  dragging: boolean;
  gap: ReactNode;
  onOpen: () => void;
  onEdit: (field: string | null) => void;
  onSave: (field: Field, value: CellValue, titles?: Record<string, string | null>) => void;
  onSelect: (mods: SelectMods) => void;
  onPointerDown: (e: PointerEvent<HTMLDivElement>) => void;
  onContextMenu: (e: MouseEvent<HTMLDivElement>) => void;
  onTitleKeyDown: (e: KeyboardEvent<HTMLButtonElement>) => void;
}) {
  const title = cardTitle(primary, record, ctx);
  const value = (f: Field) => record.fields[f.id] ?? null;
  const classes = ['tb-list__row'];
  if (selected) classes.push('tb-list__row--selected');
  if (dragging) classes.push('tb-list__row--ghost');

  return (
    <>
      {gap}
      <div
        className={classes.join(' ')}
        data-card={record.id}
        data-offset={offset}
        onPointerDown={onPointerDown}
        onContextMenu={onContextMenu}
        onClickCapture={(e: MouseEvent<HTMLDivElement>) => {
          if (phone && selecting) {
            e.preventDefault();
            e.stopPropagation();
            onSelect({});
            return;
          }
          if (!(e.metaKey || e.ctrlKey || e.shiftKey)) return;
          e.preventDefault();
          e.stopPropagation();
          onSelect({ shift: e.shiftKey, meta: e.metaKey || e.ctrlKey });
        }}
      >
        <span className="tb-list__gut">
          <span className="tb-list__handle" aria-hidden="true"><Icon name="drag" size="sm" /></span>
          <button
            type="button"
            role="checkbox"
            aria-checked={selected}
            aria-label={`Select ${title}`}
            className={selected ? 'tb-list__select tb-list__select--on' : 'tb-list__select'}
            onClick={(e) => {
              e.stopPropagation();
              onSelect({ shift: e.shiftKey });
            }}
          >
            {selected && <Icon name="check" size="xs" />}
          </button>
        </span>
        <button
          type="button"
          className={isEmpty(record.fields[primary.id]) ? 'tb-list__title tb-card__title--empty' : 'tb-list__title'}
          aria-describedby="tb-list-move-hint"
          onClick={phone && selecting ? () => onSelect({}) : onOpen}
          onKeyDown={onTitleKeyDown}
        >
          {title}
        </button>
        {fields.map((f, i) => (
          <div
            key={f.id}
            className={`tb-list__field tb-list__field--${f.type}${i === 0 ? ' tb-list__field--lead' : ''}${isEmpty(value(f)) && editing !== f.id ? ' tb-list__field--empty' : ''}`}
            data-col={f.id}
          >
            {editing === f.id ? (
              <CellEditor
                field={f}
                value={value(f)}
                ctx={ctx}
                typed={null}
                onCommit={(v, _move, titles) => {
                  onEdit(null);
                  onSave(f, v, titles);
                }}
                onCancel={() => onEdit(null)}
              />
            ) : f.type === 'checkbox' ? (
              <button type="button" role="checkbox" aria-checked={value(f) === true} aria-label={f.name} className="tb-list__check" onClick={() => onSave(f, value(f) !== true)}>
                <CellContent field={f} value={value(f)} ctx={ctx} />
              </button>
            ) : (
              <button type="button" className="tb-list__value" aria-label={`${f.name}: ${isEmpty(value(f)) ? 'empty' : cellText(f, value(f), ctx)}`} disabled={!canEdit(f)} onClick={() => onEdit(f.id)}>
                {isEmpty(value(f)) ? <span className="tb-list__placeholder">{f.name}</span> : <CellContent field={f} value={value(f)} ctx={ctx} />}
              </button>
            )}
          </div>
        ))}
      </div>
    </>
  );
}

function isEmpty(v: CellValue | undefined): boolean {
  return v === null || v === undefined || v === '' || (Array.isArray(v) && v.length === 0);
}

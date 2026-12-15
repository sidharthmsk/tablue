import type { KeyboardEvent, MouseEvent, PointerEvent } from 'react';
import type { CellValue, Field, TableRecord } from '../../shared/types.ts';
import { CellContent } from '../grid/Cell.tsx';
import { InlineEditor } from '../grid/editors/InlineEditor.tsx';
import { cellText, type CellContext } from '../grid/format.ts';

/** Values a card leaves out. */
function isEmpty(value: CellValue | undefined): boolean {
  return value === null || value === undefined || value === '' || value === false || (Array.isArray(value) && value.length === 0);
}

export function cardTitle(primary: Field, record: TableRecord | undefined, ctx: CellContext): string {
  return cellText(primary, record?.fields[primary.id], ctx) || 'Untitled';
}

/** One record on a board: its primary value, then its card fields that have values. Clicking opens it. */
export function KanbanCard({ record, primary, cardFields, ctx, held, ticked, editing, onOpen, onShiftSelect, onKeyDown, onPointerDown, onContextMenu, onEditDone }: {
  record: TableRecord;
  primary: Field;
  cardFields: Field[];
  ctx: CellContext;
  /** Picked up with the keyboard. */
  held: boolean;
  /** Ticked for a bulk edit or delete. */
  ticked: boolean;
  /** Its title is being edited in place. */
  editing: boolean;
  onOpen: () => void;
  /** Shift and click, or Shift and Enter: tick it, or untick it. */
  onShiftSelect: () => void;
  onKeyDown: (e: KeyboardEvent<HTMLDivElement>) => void;
  onPointerDown: (e: PointerEvent<HTMLDivElement>) => void;
  /** A right-click: the record's actions menu opens over the card. */
  onContextMenu?: (e: MouseEvent<HTMLDivElement>) => void;
  /** The title edit ended: the new value, or undefined when cancelled. */
  onEditDone: (value: CellValue | undefined) => void;
}) {
  const title = cardTitle(primary, record, ctx);
  const empty = isEmpty(record.fields[primary.id]);
  const filled = cardFields.filter((f) => !isEmpty(record.fields[f.id]));
  // Assignees share one quiet line; everything else keeps its label above the value.
  const meta = filled.filter((f) => f.type === 'user');
  const rows = filled.filter((f) => f.type !== 'user');
  return (
    <div
      role="button"
      tabIndex={0}
      data-card={record.id}
      aria-roledescription="card"
      aria-label={title}
      aria-pressed={ticked}
      className={held ? 'tb-card tb-card--held' : ticked ? 'tb-card tb-card--ticked' : 'tb-card'}
      onClick={(e) => {
        if (e.shiftKey) {
          onShiftSelect();
          return;
        }
        if (!editing) onOpen();
      }}
      onKeyDown={(e) => {
        if (editing || e.target !== e.currentTarget) return;
        if (e.key === 'Enter' && e.shiftKey && !held) {
          e.preventDefault();
          onShiftSelect();
          return;
        }
        if (e.key === 'Enter' && !held) {
          e.preventDefault();
          onOpen();
          return;
        }
        onKeyDown(e);
      }}
      onPointerDown={(e) => {
        if (!editing) onPointerDown(e);
      }}
      onContextMenu={onContextMenu}
    >
      {editing ? (
        <div onClick={(e) => e.stopPropagation()}>
          <InlineEditor
            field={primary}
            value={record.fields[primary.id] ?? null}
            ctx={ctx}
            typed={null}
            onCommit={(value) => onEditDone(value)}
            onCancel={() => onEditDone(undefined)}
          />
        </div>
      ) : (
        <div className={empty ? 'tb-card__title tb-card__title--empty' : 'tb-card__title'}>{title}</div>
      )}
      {rows.map((f) => (
        <div key={f.id} className="tb-card__field">
          <span className="tb-card__label">{f.name}</span>
          <span className="tb-card__value">
            <span className="tb-sr-only">{f.name}: </span>
            <CellContent field={f} value={record.fields[f.id]} ctx={ctx} />
          </span>
        </div>
      ))}
      {meta.length > 0 && (
        <div className="tb-card__meta">
          {meta.map((f, i) => (
            <span key={f.id} className="tb-card__meta-item">
              {i > 0 && <span className="tb-card__sep" aria-hidden="true">·</span>}
              <span className="tb-card__meta-label">{f.name}</span>
              <span className="tb-sr-only">: </span>
              <CellContent field={f} value={record.fields[f.id]} ctx={ctx} />
            </span>
          ))}
        </div>
      )}
    </div>
  );
}

import { useRef, useState } from 'react';
import type { CellValue, Field, FieldType, TagColor, UpdateFieldRequest } from '../../../shared/types.ts';
import { api, asApiError } from '../../api.ts';
import { AttachmentEditor } from '../../files/AttachmentEditor.tsx';
import { attachmentsOf } from '../../files/files.ts';
import { Popover } from '../../ui/Popover.tsx';
import { loadTable } from '../../stores/tables.ts';
import { showToast } from '../../stores/toasts.ts';
import { DatePicker } from '../../ui/DatePicker.tsx';
import { CellContent } from '../Cell.tsx';
import type { CellContext } from '../format.ts';
import type { Move } from '../range.ts';
import { ChoicePicker, choiceOptions, userOptions } from './ChoicePicker.tsx';
import { InlineEditor } from './InlineEditor.tsx';
import { LinkPicker } from './LinkPicker.tsx';
import { LongTextEditor } from './LongTextEditor.tsx';
import { namesOf, savedNames } from './options.ts';
import { OptionsPicker } from './OptionsPicker.tsx';
import { useCellAnchor } from './useCellAnchor.ts';

/** How an edit ended: move the selection, keep it ('stay'), or leave focus where it went (null: a blur or a press elsewhere). */
export type EditMove = Move | 'stay' | null;

export interface CellEditorProps {
  field: Field;
  value: CellValue;
  ctx: CellContext;
  /** The key that started the edit, which replaces the value; null for Enter or a double-click. */
  typed: string | null;
  /** `titles` carries the titles of newly linked records, for link pickers. */
  onCommit: (value: CellValue, move: EditMove, titles?: Record<string, string | null>) => void;
  onCancel: () => void;
}

const EDITABLE = new Set<FieldType>(['text', 'number', 'currency', 'email', 'phone', 'url', 'date', 'dateTime', 'longText', 'singleSelect', 'multiSelect', 'user', 'link', 'attachment']);

/** Whether a grid cell of this field opens an editor. Checkboxes toggle instead. */
export function canEdit(field: Field): boolean {
  return !field.broken && EDITABLE.has(field.type);
}

/** The editor for one grid cell, chosen by field type. */
export function CellEditor(props: CellEditorProps) {
  switch (props.field.type) {
    case 'longText':
      return <LongTextCell {...props} />;
    case 'singleSelect':
    case 'user':
      return <ChoiceCell {...props} />;
    case 'multiSelect':
      return <OptionsCell {...props} />;
    case 'link':
      return <LinkCell {...props} />;
    case 'attachment':
      return <AttachmentCell {...props} />;
    case 'date':
    case 'dateTime':
      return <DateCell {...props} />;
    default:
      return <InlineEditor {...props} />;
  }
}

function LongTextCell({ field, value, ctx, typed, onCommit, onCancel }: CellEditorProps) {
  const [ref, anchor] = useCellAnchor();
  return (
    <>
      <span ref={ref} className="tb-cell__anchor" aria-hidden="true" />
      <CellContent field={field} value={value} ctx={ctx} />
      {anchor && (
        <LongTextEditor anchor={anchor} label={field.name} value={typeof value === 'string' ? value : null} typed={typed} onCommit={onCommit} onCancel={onCancel} />
      )}
    </>
  );
}

function ChoiceCell({ field, value, ctx, typed, onCommit, onCancel }: CellEditorProps) {
  const [ref, anchor] = useCellAnchor();
  const current = typeof value === 'string' ? value : null;
  const options = field.type === 'user' ? userOptions(ctx.users, current) : choiceOptions(field);
  return (
    <>
      <span ref={ref} className="tb-cell__anchor" aria-hidden="true" />
      <CellContent field={field} value={value} ctx={ctx} />
      {anchor && (
        <ChoicePicker
          anchor={anchor}
          label={field.name}
          options={options}
          value={current}
          query={typed ?? ''}
          // Clearing sends null, for a user field too: the server refuses "".
          onPick={(v) => onCommit(v, 'stay')}
          onCancel={onCancel}
          // A press outside ends the edit without a change and leaves focus where the press went.
          onDismiss={() => onCommit(value, null)}
          // Tab ends the edit unchanged and moves, like the inline editors.
          onTab={(move) => onCommit(value, move)}
          onCreate={field.type === 'singleSelect' ? (name) => void addChoice(field, name).then((ok) => onCommit(ok ? name : value, 'stay')) : undefined}
        />
      )}
    </>
  );
}

function OptionsCell({ field, value, ctx, typed, onCommit, onCancel }: CellEditorProps) {
  const [ref, anchor] = useCellAnchor();
  const names = namesOf(value);
  return (
    <>
      <span ref={ref} className="tb-cell__anchor" aria-hidden="true" />
      <CellContent field={field} value={value} ctx={ctx} />
      {anchor && (
        <OptionsPicker
          anchor={anchor}
          field={field}
          value={names}
          query={typed ?? ''}
          // A press outside saves and leaves focus where the press went.
          onCommit={(next, picked) => onCommit(savedNames(next), picked ? 'stay' : null)}
          onCancel={onCancel}
          onTab={(next, move) => onCommit(savedNames(next), move)}
        />
      )}
    </>
  );
}

function DateCell({ field, value, ctx, typed, onCommit, onCancel }: CellEditorProps) {
  const [ref, anchor] = useCellAnchor();
  return (
    <>
      <span ref={ref} className="tb-cell__anchor" aria-hidden="true" />
      <CellContent field={field} value={value} ctx={ctx} />
      {anchor && (
        <DatePicker
          anchor={anchor}
          label={field.name}
          value={typeof value === 'string' ? value : null}
          zone={field.type === 'dateTime' ? (field.options.timeZone ?? 'UTC') : undefined}
          typed={typed}
          onPick={(v) => onCommit(v, 'stay')}
          onCancel={onCancel}
          // A press outside with nothing typed ends the edit unchanged and leaves focus where the press went.
          onDismiss={() => onCommit(value, null)}
        />
      )}
    </>
  );
}

// The typed key isn't carried into the search: a link picker always starts empty.
function LinkCell({ field, value, ctx, onCommit, onCancel }: CellEditorProps) {
  const [ref, anchor] = useCellAnchor();
  const ids = Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : [];
  const saved = (next: string[]) => (next.length > 0 ? next : null);
  return (
    <>
      <span ref={ref} className="tb-cell__anchor" aria-hidden="true" />
      <CellContent field={field} value={value} ctx={ctx} />
      {anchor && field.options.linkTableId && (
        <LinkPicker
          anchor={anchor}
          tableId={field.options.linkTableId}
          label={field.name}
          single={field.options.single === true}
          value={ids}
          titles={ctx.titles}
          // A press outside saves and leaves focus where the press went.
          onCommit={(next, titles, picked) => onCommit(saved(next), picked ? 'stay' : null, titles)}
          onCancel={onCancel}
          onTab={(next, titles, move) => onCommit(saved(next), move, titles)}
        />
      )}
    </>
  );
}

const COLORS: TagColor[] = ['blue', 'green', 'orange', 'purple', 'red', 'yellow', 'gray'];

/** Adds an option to a single select, from its picker. False, after a toast, when the server refuses. */
/**
 * A popover with the cell's files. Uploads and removals collect there and are
 * saved together when it closes, by a press outside, Esc or Done.
 */
function AttachmentCell({ field, value, ctx, onCommit }: CellEditorProps) {
  const [ref, anchor] = useCellAnchor();
  const [files, setFiles] = useState(() => attachmentsOf(value));
  const done = useRef(false);
  function finish(move: EditMove) {
    if (done.current) return;
    done.current = true;
    onCommit(files.length > 0 ? files : null, move);
  }
  return (
    <>
      <span ref={ref} className="tb-cell__anchor" aria-hidden="true" />
      <CellContent field={field} value={value} ctx={ctx} />
      {anchor && (
        <Popover anchor={anchor} label={field.name} className="tb-picker tb-picker--files" onClose={() => finish(null)} onEscape={() => finish('stay')}>
          <AttachmentEditor label={field.name} files={files} onChange={setFiles} autoFocus />
          <div className="tb-picker__footer">
            <button type="button" className="tb-btn tb-btn--sm tb-btn--primary" onClick={() => finish('stay')}>Done</button>
          </div>
        </Popover>
      )}
    </>
  );
}

export async function addChoice(field: Field, name: string): Promise<boolean> {
  const choices = field.options.choices ?? [];
  const color = COLORS[choices.length % COLORS.length];
  try {
    await api('PATCH', `/fields/${field.id}`, { options: { ...field.options, choices: [...choices, { name, color }] } } satisfies UpdateFieldRequest);
    await loadTable(field.tableId);
    return true;
  } catch (e) {
    showToast(`Couldn't add “${name}”: ${asApiError(e).message}`);
    return false;
  }
}

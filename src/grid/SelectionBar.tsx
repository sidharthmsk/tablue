import { useId, useRef, useState } from 'react';
import type { CellValue, Field } from '../../shared/types.ts';
import { Menu } from '../ui/Menu.tsx';
import { Popover } from '../ui/Popover.tsx';
import { Icon } from '../ui/Icon.tsx';
import { FieldInput } from './editors/FieldInput.tsx';
import type { CellContext } from './format.ts';

type Open = { kind: 'fields'; anchor: HTMLElement } | { kind: 'value'; anchor: HTMLElement; field: Field } | null;

/** Replaces the toolbar in selection mode: set a field on every ticked record, delete them, or stop selecting. */
export function SelectionBar({ count, fields, ctx, onApply, onDelete, onCancel }: {
  count: number;
  /** The fields a bulk edit can set. */
  fields: Field[];
  ctx: CellContext;
  onApply: (field: Field, value: CellValue) => Promise<void>;
  onDelete: () => void;
  onCancel: () => void;
}) {
  const [open, setOpen] = useState<Open>(null);
  const editButton = useRef<HTMLButtonElement>(null);
  const records = `${count.toLocaleString()} ${count === 1 ? 'record' : 'records'}`;

  return (
    <div className="tb-selection-bar" role="toolbar" aria-label={`${records} selected`}>
      <span className="tb-selection-bar__count">{count.toLocaleString()} selected</span>
      <span className="tb-selection-bar__divider" aria-hidden="true" />
      <button
        ref={editButton}
        type="button"
        className="tb-selection-bar__btn"
        aria-haspopup="menu"
        aria-expanded={open !== null}
        disabled={count === 0 || fields.length === 0}
        onClick={(e) => setOpen(open ? null : { kind: 'fields', anchor: e.currentTarget })}
      >
        Edit field
        <Icon name="chevron" size="sm" />
      </button>
      <button type="button" className="tb-selection-bar__btn tb-selection-bar__delete" disabled={count === 0} onClick={onDelete}>
        Delete
      </button>
      <span className="tb-selection-bar__divider" aria-hidden="true" />
      <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost tb-selection-bar__cancel" onClick={onCancel}>
        Cancel
      </button>
      {open?.kind === 'fields' && (
        <Menu
          anchor={open.anchor}
          label="Field to edit"
          items={fields.map((field) => ({ label: field.name, onSelect: () => setOpen({ kind: 'value', anchor: editButton.current ?? open.anchor, field }) }))}
          onClose={() => setOpen((o) => (o?.kind === 'fields' ? null : o))}
        />
      )}
      {open?.kind === 'value' && (
        <BulkValue
          anchor={open.anchor}
          field={open.field}
          ctx={ctx}
          applyLabel={`Apply to ${records}`}
          onApply={async (value) => {
            setOpen(null);
            await onApply(open.field, value);
          }}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  );
}

export function BulkValue({ anchor, field, ctx, applyLabel, onApply, onClose }: {
  anchor: HTMLElement;
  field: Field;
  ctx: CellContext;
  applyLabel: string;
  onApply: (value: CellValue) => void;
  onClose: () => void;
}) {
  const id = useId();
  const [value, setValue] = useState<CellValue>(field.type === 'checkbox' ? false : null);
  // A text input commits on blur, which comes just before the Apply click.
  const latest = useRef(value);
  return (
    <Popover anchor={anchor} label={`Set ${field.name}`} className="tb-popover--bulk" onClose={onClose}>
      <label className="tb-field__label" htmlFor={id}>{field.name}</label>
      <FieldInput
        id={id}
        field={field}
        value={value}
        ctx={ctx}
        onCommit={(v) => {
          latest.current = v;
          setValue(v);
        }}
      />
      <div className="tb-popover__actions">
        <button type="button" className="tb-btn tb-btn--sm tb-btn--primary" onClick={() => onApply(latest.current)}>
          {applyLabel}
        </button>
      </div>
    </Popover>
  );
}

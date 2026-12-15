import { useRef, useState } from 'react';
import type { CellValue, Field } from '../../shared/types.ts';
import type { CellContext } from '../grid/format.ts';
import { BulkValue } from '../grid/SelectionBar.tsx';
import { Icon } from '../ui/Icon.tsx';
import { Menu } from '../ui/Menu.tsx';

type Open =
  | { kind: 'move'; anchor: HTMLElement }
  | { kind: 'set'; anchor: HTMLElement }
  | { kind: 'value'; anchor: HTMLElement; field: Field }
  | null;

/** The bar that floats over the list while rows are selected. */
export function BulkBar({ count, fields, moveField, ctx, onMove, onSet, onDuplicate, onDelete, onClear }: {
  count: number;
  fields: Field[];
  moveField: Field | null;
  ctx: CellContext;
  onMove: (value: string | null) => Promise<void>;
  onSet: (field: Field, value: CellValue) => Promise<void>;
  onDuplicate: () => Promise<void>;
  onDelete: () => void;
  onClear: () => void;
}) {
  const [open, setOpen] = useState<Open>(null);
  const setButton = useRef<HTMLButtonElement>(null);
  const button = 'tb-btn tb-btn--sm tb-btn--ghost tb-list-bulk__btn';

  return (
    <div className="tb-list-bulk" role="toolbar" aria-label="Selected records">
      <span className="tb-list-bulk__count" aria-label={`${count.toLocaleString()} selected`}>
        <span className="tb-list-bulk__long">{count.toLocaleString()} selected</span>
        <span className="tb-list-bulk__short">{count.toLocaleString()}</span>
      </span>
      <span className="tb-list-bulk__divider" aria-hidden="true" />
      {moveField && (
        <button
          type="button"
          className={`${button} tb-list-bulk__move`}
          aria-haspopup="menu"
          aria-expanded={open?.kind === 'move'}
          onClick={(e) => setOpen(open?.kind === 'move' ? null : { kind: 'move', anchor: e.currentTarget })}
        >
          <span className="tb-list-bulk__long">Move to {moveField.name}…</span>
          <span className="tb-list-bulk__short">Move</span>
          <Icon name="chevron" size="sm" />
        </button>
      )}
      <button
        ref={setButton}
        type="button"
        className={`${button} tb-list-bulk__set`}
        aria-haspopup="menu"
        aria-expanded={open?.kind === 'set' || open?.kind === 'value'}
        onClick={(e) => setOpen(open?.kind === 'set' ? null : { kind: 'set', anchor: e.currentTarget })}
      >
        <span className="tb-list-bulk__long">Set field…</span>
        <span className="tb-list-bulk__short">Set</span>
      </button>
      <button type="button" className={`${button} tb-list-bulk__duplicate`} aria-label="Duplicate" title="Duplicate" onClick={() => void onDuplicate()}>
        <Icon name="copy" size="sm" />
        <span className="tb-list-bulk__long">Duplicate</span>
      </button>
      <button type="button" className={`${button} tb-list-bulk__delete`} onClick={onDelete}>Delete</button>
      <button type="button" className={`${button} tb-list-bulk__close`} aria-label="Clear selection" onClick={onClear}>
        <Icon name="close" size="sm" />
      </button>

      {open?.kind === 'move' && moveField && (
        <Menu
          anchor={open.anchor}
          label={`Move to ${moveField.name}`}
          items={[
            { label: `No ${moveField.name}`, onSelect: () => void onMove(null) },
            ...(moveField.options.choices ?? []).map((choice) => ({ label: choice.name, onSelect: () => void onMove(choice.name) })),
          ]}
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === 'set' && (
        <Menu
          anchor={open.anchor}
          label="Field to set"
          items={fields.map((field) => ({
            label: field.name,
            onSelect: () => setOpen({ kind: 'value', anchor: setButton.current ?? open.anchor, field }),
          }))}
          onClose={() => setOpen((o) => (o?.kind === 'set' ? null : o))}
        />
      )}
      {open?.kind === 'value' && (
        <BulkValue
          anchor={open.anchor}
          field={open.field}
          ctx={ctx}
          applyLabel={`Set ${open.field.name}`}
          onApply={async (value) => {
            setOpen(null);
            await onSet(open.field, value);
          }}
          onClose={() => setOpen(null)}
        />
      )}
    </div>
  );
}

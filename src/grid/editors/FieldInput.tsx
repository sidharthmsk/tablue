import { lazy, Suspense, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { parseValue } from '../../../shared/paste.ts';
import type { CellValue, Field } from '../../../shared/types.ts';
import { DateInput } from '../../ui/DatePicker.tsx';
import { Icon } from '../../ui/Icon.tsx';
import { CellContent } from '../Cell.tsx';
import { editText, idleText, type CellContext } from '../format.ts';
import { addChoice } from './CellEditor.tsx';
import { ChoicePicker, choiceOptions, userOptions } from './ChoicePicker.tsx';
import { LinkPicker } from './LinkPicker.tsx';
import { namesOf, savedNames } from './options.ts';
import { OptionsPicker } from './OptionsPicker.tsx';
import { AttachmentEditor } from '../../files/AttachmentEditor.tsx';
import { attachmentsOf } from '../../files/files.ts';

// tiptap is big, so it loads the first time a long text field shows.
const MarkdownInput = lazy(() => import('./MarkdownInput.tsx'));

interface Props {
  /** For a <label htmlFor>. */
  id?: string;
  field: Field;
  value: CellValue;
  ctx: CellContext;
  /** `titles` carries the titles of newly linked records. */
  onCommit: (value: CellValue, titles?: Record<string, string | null>) => void;
}

/** One field's value, always shown as an editor: the record sheet, and later forms. */
export function FieldInput(props: Props) {
  const { id, field, value, onCommit } = props;
  switch (field.type) {
    case 'checkbox':
      return <input id={id} type="checkbox" className="tb-checkbox" checked={value === true} onChange={(e) => onCommit(e.target.checked)} />;
    case 'singleSelect':
    case 'user':
      return <ChoiceInput {...props} />;
    case 'multiSelect':
      return <OptionsInput {...props} />;
    case 'link':
      return <LinkInput {...props} />;
    case 'attachment':
      return (
        <AttachmentEditor
          label={field.name}
          files={attachmentsOf(value)}
          // Every upload or removal saves at once.
          onChange={(next) => onCommit(next.length > 0 ? next : null)}
        />
      );
    case 'date':
    case 'dateTime':
      return <DateInput id={id} label={field.name} field={field} value={typeof value === 'string' ? value : null} onChange={onCommit} />;
    case 'longText':
      return (
        <Suspense fallback={<div className="tb-input tb-markdown" />}>
          <MarkdownInput {...props} />
        </Suspense>
      );
    default:
      return <TextInput {...props} />;
  }
}

/** Text-like fields, numbers and currency. Saves on blur or Enter; Esc puts the saved value back. */
function TextInput({ id, field, value, ctx, onCommit }: Props) {
  const [text, setText] = useState(() => idleText(field, value));
  const [error, setError] = useState<string | null>(null);
  const focused = useRef(false);
  // Typed in since the last save, so a blur saves; an untouched field takes live updates instead.
  const dirty = useRef(false);
  const reverting = useRef(false);

  // A live update shows unless the person is typing in this field.
  useEffect(() => {
    if (focused.current) return;
    setText(idleText(field, value));
    setError(null);
  }, [value]);

  function commit(settle = false) {
    if (!dirty.current) return;
    const parsed = parseValue(field, text, { users: ctx.users });
    if (!parsed.ok) return setError(`That doesn't fit ${field.name}`);
    dirty.current = false;
    setError(null);
    // Saved on blur: go back to the formatted value. Enter keeps the text as typed.
    if (settle) setText(idleText(field, parsed.value));
    onCommit(parsed.value);
  }

  const handlers = {
    onFocus: () => {
      focused.current = true;
      // Typing needs the raw value, not "US$4,200".
      if (!dirty.current) setText(editText(field, value));
    },
    onBlur: () => {
      focused.current = false;
      if (reverting.current) {
        reverting.current = false;
        return;
      }
      if (dirty.current) commit(true);
      // Unchanged: show anything that arrived while it had focus, formatted.
      else setText(idleText(field, value));
    },
    onKeyDown: (e: KeyboardEvent<HTMLInputElement>) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        reverting.current = true;
        dirty.current = false;
        setText(idleText(field, value));
        setError(null);
        e.currentTarget.blur();
      } else if (e.key === 'Enter') {
        e.preventDefault();
        commit();
      }
    },
    onChange: (e: { target: HTMLInputElement }) => {
      dirty.current = true;
      setText(e.target.value);
      setError(null);
    },
  };

  return (
    <>
      <input
        id={id}
        className={`tb-input${field.type === 'url' ? ' tb-input--url' : ''}`}
        inputMode={field.type === 'number' || field.type === 'currency' ? 'decimal' : undefined}
        aria-invalid={error ? true : undefined}
        value={text}
        {...handlers}
      />
      {error && <span className="tb-field__error">{error}</span>}
    </>
  );
}

function ChoiceInput({ id, field, value, ctx, onCommit }: Props) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const current = typeof value === 'string' ? value : null;
  return (
    <>
      <button id={id} type="button" className="tb-value-btn" aria-haspopup="listbox" aria-expanded={anchor !== null} onClick={(e) => setAnchor(e.currentTarget)}>
        <span className="tb-value-btn__text">
          {current === null ? <span className="tb-muted">Choose…</span> : <CellContent field={field} value={value} ctx={ctx} />}
        </span>
        {/* The caret is what says "a list opens here", so an empty field doesn't read as a text box. */}
        <Icon name="chevron" size="sm" />
      </button>
      {anchor && (
        <ChoicePicker
          anchor={anchor}
          label={field.name}
          options={field.type === 'user' ? userOptions(ctx.users, current) : choiceOptions(field)}
          value={current}
          // Clearing sends null, for a user field too: the server refuses "".
          onPick={(v) => {
            setAnchor(null);
            onCommit(v);
            anchor.focus();
          }}
          onCancel={() => setAnchor(null)}
          onCreate={field.type === 'singleSelect' ? (name) => {
            setAnchor(null);
            void addChoice(field, name).then((ok) => ok && onCommit(name));
          } : undefined}
        />
      )}
    </>
  );
}

function OptionsInput({ id, field, value, ctx, onCommit }: Props) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const names = namesOf(value);
  return (
    <div className="tb-options-input">
      {names.length > 0 && <CellContent field={field} value={value} ctx={ctx} />}
      <button id={id} type="button" className="tb-btn tb-btn--sm tb-btn--ghost" aria-haspopup="dialog" aria-expanded={anchor !== null} onClick={(e) => setAnchor(e.currentTarget)}>
        <Icon name="plus" size={14} />
        {names.length > 0 ? 'Change' : 'Add an option'}
      </button>
      {anchor && (
        <OptionsPicker
          anchor={anchor}
          field={field}
          value={names}
          onCommit={(next, picked) => {
            setAnchor(null);
            if (JSON.stringify(next) !== JSON.stringify(names)) onCommit(savedNames(next));
            if (picked) anchor.focus();
          }}
          onCancel={() => setAnchor(null)}
        />
      )}
    </div>
  );
}

function LinkInput({ id, field, value, ctx, onCommit }: Props) {
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const ids = Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : [];
  return (
    <div className="tb-link-input">
      {ids.length > 0 && <CellContent field={field} value={value} ctx={ctx} />}
      <button id={id} type="button" className="tb-btn tb-btn--sm tb-btn--ghost" aria-haspopup="dialog" aria-expanded={anchor !== null} onClick={(e) => setAnchor(e.currentTarget)}>
        <Icon name="plus" size="sm" />
        {ids.length > 0 ? 'Change' : 'Add a record'}
      </button>
      {anchor && field.options.linkTableId && (
        <LinkPicker
          anchor={anchor}
          tableId={field.options.linkTableId}
          label={field.name}
          single={field.options.single === true}
          value={ids}
          titles={ctx.titles}
          // A press outside saves too, and leaves focus where the press went.
          onCommit={(next, titles, picked) => {
            setAnchor(null);
            onCommit(next.length > 0 ? next : null, titles);
            if (picked) anchor.focus();
          }}
          onCancel={() => setAnchor(null)}
        />
      )}
    </div>
  );
}

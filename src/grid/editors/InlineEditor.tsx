import { useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { parseValue } from '../../../shared/paste.ts';
import { showToast } from '../../stores/toasts.ts';
import { editText } from '../format.ts';
import type { CellEditorProps, EditMove } from './CellEditor.tsx';

/** An input inside the cell, for text-like fields, numbers and currency. */
export function InlineEditor({ field, value, ctx, typed, onCommit, onCancel }: CellEditorProps) {
  const isNumber = field.type === 'number' || field.type === 'currency';
  const [text, setText] = useState(() => (typed !== null ? typed : editText(field, value)));
  const [invalid, setInvalid] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  // Set once the edit has ended, so the blur that follows a commit doesn't commit again.
  const done = useRef(false);

  useLayoutEffect(() => {
    const node = input.current!;
    node.focus({ preventScroll: true });
    if (typed === null) node.select();
    else node.setSelectionRange(node.value.length, node.value.length);
  }, []);

  function commit(move: EditMove): boolean {
    if (done.current) return true;
    const parsed = parseValue(field, text, { users: ctx.users });
    if (!parsed.ok) {
      setInvalid(true);
      return false;
    }
    done.current = true;
    onCommit(parsed.value, move);
    return true;
  }

  const hint = invalid && input.current ? hintFor(field.type) : null;
  const rect = hint ? input.current!.getBoundingClientRect() : null;
  return (
    <>
    {hint && rect && createPortal(
      <div className="tb-cell-hint" role="alert" style={{ top: rect.bottom + 4, left: rect.left }}>
        {hint} <span className="tb-cell-hint__keys">Esc to cancel</span>
      </div>,
      document.body,
    )}
    <input
      ref={input}
      className="tb-cell-input"
      inputMode={isNumber ? 'decimal' : undefined}
      aria-label={field.name}
      aria-invalid={invalid || undefined}
      value={text}
      onChange={(e) => {
        setText(e.target.value);
        setInvalid(false);
      }}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          commit('down');
        } else if (e.key === 'Tab') {
          e.preventDefault();
          commit(e.shiftKey ? 'left' : 'right');
        } else if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          if (done.current) return;
          done.current = true;
          onCancel();
        }
      }}
      onBlur={() => {
        if (commit(null)) return;
        // Focus went elsewhere with a value that doesn't fit: drop it, and leave focus alone.
        done.current = true;
        showToast(`That doesn't fit ${field.name}`);
        onCommit(value, null);
      }}
    />
    </>
  );
}

function hintFor(type: string): string {
  switch (type) {
    case 'number': return 'Enter a number, like 42 or 3.5.';
    case 'currency': return 'Enter an amount, like 1200 or 99.95.';
    case 'email': return 'Enter an email address, like ada@example.com.';
    case 'url': return 'Enter a web address, like example.com.';
    case 'phone': return 'Enter a phone number.';
    default: return "That value doesn't fit this field.";
  }
}

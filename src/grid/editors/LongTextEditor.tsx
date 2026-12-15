import { useLayoutEffect, useRef, useState } from 'react';
import { MOD } from '../../ui/keys.ts';
import { Popover } from '../../ui/Popover.tsx';
import type { EditMove } from './CellEditor.tsx';

/** A textarea in a popover. Enter adds a line; ⌘Enter, Tab or a press outside saves; Esc cancels. */
export function LongTextEditor({ anchor, label, value, typed, onCommit, onCancel }: {
  anchor: HTMLElement;
  label: string;
  value: string | null;
  typed: string | null;
  onCommit: (value: string | null, move: EditMove) => void;
  onCancel: () => void;
}) {
  const [text, setText] = useState(typed ?? value ?? '');
  const area = useRef<HTMLTextAreaElement>(null);
  const done = useRef(false);

  // The popover focuses the textarea; put the caret at the end.
  useLayoutEffect(() => {
    const t = area.current!;
    t.setSelectionRange(t.value.length, t.value.length);
  }, []);

  function save(move: EditMove) {
    if (done.current) return;
    done.current = true;
    onCommit(text.trim() === '' ? null : text, move);
  }

  return (
    <Popover anchor={anchor} label={label} className="tb-popover--text" onClose={() => save(null)} onEscape={onCancel}>
      <textarea
        ref={area}
        className="tb-input tb-textarea"
        aria-label={label}
        rows={6}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
            e.preventDefault();
            save('stay');
          } else if (e.key === 'Tab') {
            e.preventDefault();
            save(e.shiftKey ? 'left' : 'right');
          }
        }}
      />
      <p className="tb-popover__hint">{MOD}Enter to save · Esc to cancel</p>
    </Popover>
  );
}

import { useEffect, useRef } from 'react';
import { MOD } from '../ui/keys.ts';

const GROUPS: { title: string; keys: [string, string][] }[] = [
  {
    title: 'Anywhere',
    keys: [
      [`${MOD}K`, 'Search tables, views, records and actions'],
      [`${MOD}\\`, 'Show or hide the sidebar'],
      ['/', 'Filter the sidebar'],
      ['?', 'Show these shortcuts'],
    ],
  },
  {
    title: 'In a table',
    keys: [
      ['↑ ↓ ← →', 'Move between cells'],
      ['Shift + arrows', 'Select a range of cells'],
      ['Enter', 'Edit the cell'],
      ['Any key', 'Start typing a new value'],
      ['Space', 'Open the record'],
      ['Esc', 'Cancel the edit, or clear the selection'],
      ['Delete', 'Clear the selected cells'],
      [`${MOD}C / ${MOD}V`, 'Copy and paste cells, also to and from spreadsheets'],
      [`${MOD}Z / ${MOD}⇧Z`, 'Undo and redo'],
      [`/ or ${MOD}F`, 'Search the records in this view'],
      ['Right-click', 'Record actions'],
    ],
  },
];

/** A cheat sheet of every keyboard shortcut. */
export function Shortcuts({ onClose }: { onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      className="tb-dialog tb-shortcuts"
      aria-labelledby="tb-shortcuts-title"
      onClose={onClose}
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="tb-row" style={{ marginBottom: 12 }}>
        <h2 id="tb-shortcuts-title" className="tb-dialog__title" style={{ flex: 1 }}>Keyboard shortcuts</h2>
        <button type="button" className="tb-btn tb-btn--sm tb-btn--ghost" onClick={onClose} autoFocus>Close</button>
      </div>
      {GROUPS.map((g) => (
        <section key={g.title} className="tb-shortcuts__group">
          <h3 className="tb-shortcuts__title">{g.title}</h3>
          <dl className="tb-shortcuts__list">
            {g.keys.map(([k, what]) => (
              <div key={k} className="tb-shortcuts__row">
                <dt><kbd className="tb-key">{k}</kbd></dt>
                <dd>{what}</dd>
              </div>
            ))}
          </dl>
        </section>
      ))}
    </dialog>
  );
}
